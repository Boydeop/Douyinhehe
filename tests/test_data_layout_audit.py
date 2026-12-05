"""Regressions for zero-valued manifests, lossless measured CTA and finite money."""
import csv
from decimal import Decimal
import json
from pathlib import Path

import pytest

from douyinhehe.batch import read_manifest, parse_manifest_row
from douyinhehe.affiliate_reports import import_report, prepare_report
from douyinhehe.overlay_layout import layout_cta, cached_font, font_path
from douyinhehe.media import EditPreset, make_overlay


def row_for(tmp_path):
    video = tmp_path / 'clip.mp4'
    video.write_bytes(b'fixture')
    return {'file':video.name, 'original_url':'local://fixture', 'commercial':True, 'derivative':True}


@pytest.mark.parametrize('number', [0, '0', 0.0, '0.0'])
def test_manifest_preserves_desaturation_and_rejects_zero_contrast(tmp_path, number):
    row = row_for(tmp_path) | {'saturation':number}
    manifest = tmp_path / 'manifest.json'
    manifest.write_text(json.dumps([row]))
    assert read_manifest(manifest)[0].saturation == 0
    row['contrast'] = number
    manifest.write_text(json.dumps([row]))
    with pytest.raises(ValueError, match='Dòng 1'):
        read_manifest(manifest)


@pytest.mark.parametrize('empty', [None, '', '  '])
def test_manifest_defaults_only_when_missing_or_blank(tmp_path, empty):
    row = row_for(tmp_path) | {'contrast':empty, 'saturation':empty}
    item = parse_manifest_row(row, tmp_path)
    assert item.contrast == item.saturation == 1
    item.validate()


def test_json_and_csv_share_numeric_normalization(tmp_path):
    row = row_for(tmp_path) | {'saturation':0, 'brightness':0, 'trim_start':0, 'trim_end':0}
    csv_path = tmp_path/'manifest.csv'
    with csv_path.open('w', newline='', encoding='utf-8') as stream:
        writer=csv.DictWriter(stream, fieldnames=list(row))
        writer.writeheader()
        writer.writerow(row)
    json_path=tmp_path/'manifest.json'
    json_path.write_text(json.dumps([row]))
    assert read_manifest(csv_path) == read_manifest(json_path)


@pytest.mark.parametrize('bad', ['NaN','Infinity','-Infinity',True])
def test_manifest_rejects_non_numeric_finite_settings(tmp_path, bad):
    with pytest.raises(ValueError):
        parse_manifest_row(row_for(tmp_path)|{'saturation':bad},tmp_path)


@pytest.mark.parametrize('size', [(256,256),(720,1280),(1080,1920),(1280,720)])
@pytest.mark.parametrize('text', [
    'MUA NGAY SẢN PHẨM ƯU ĐÃI HÔM NAY',
    'Đây là sản phẩm được giới thiệu trong video, đọc kỹ mô tả và xem ưu đãi trong trang kênh trước khi quyết định mua nhé. PHẦN CUỐI!',
    'W'*140])
def test_layout_keeps_every_character_and_fits_measured_bounds(size, text):
    assert len(text) <= 140
    width,height=size
    result=layout_cta(text,width,height,90)
    assert ''.join(''.join(line.text.split()) for line in result.lines) == ''.join(text.split())
    assert result.background and 0 <= result.background[1] < result.background[3] <= height
    for line in result.lines:
        left,top,right,bottom=line.bounds
        assert 0 <= left <= right <= width and 0 <= top <= bottom <= height
        assert result.background[0] <= left and right <= result.background[2]
        assert result.background[1] <= top and bottom <= result.background[3]


def test_layout_and_font_cache_are_reused_without_losing_preview_scaling(tmp_path):
    from PIL import Image, ImageChops
    from douyinhehe.editor_ops import preview_preset
    layout_cta.cache_clear()
    cached_font.cache_clear()
    text='Mua sản phẩm trong trang kênh và đọc kỹ mô tả trước khi đặt hàng.'
    preset=EditPreset(width=720,height=1280,cta=text,cta_font_size=90)
    make_overlay(preset,tmp_path/'final.png')
    misses=cached_font.cache_info().misses
    make_overlay(preset,tmp_path/'again.png')
    assert cached_font.cache_info().misses == misses
    assert layout_cta.cache_info().hits > 0
    sample=preview_preset(preset,source_duration=5)
    make_overlay(sample,tmp_path/'preview.png')
    expected=Image.open(tmp_path/'final.png').resize((sample.width,sample.height),Image.Resampling.LANCZOS)
    assert not ImageChops.difference(expected,Image.open(tmp_path/'preview.png')).getbbox()


def report_file(tmp_path, values):
    path=tmp_path/'report.csv'
    with path.open('w',encoding='utf-8',newline='') as stream:
        writer=csv.writer(stream)
        writer.writerow(['campaign','video_id','platform','views','clicks','orders','commission'])
        for value in values:
            writer.writerow(['campaign','video','youtube',1000,10,1,value])
    return path


@pytest.mark.parametrize('bad', ['NaN','nan','sNaN','Infinity','-Infinity','inf','1e999999'])
def test_non_finite_or_out_of_range_commission_is_rejected_before_aggregation(tmp_path,bad):
    with pytest.raises(ValueError,match='Dòng 2'):
        prepare_report(report_file(tmp_path,['10',bad]))


def test_money_is_added_as_decimal_then_rounded_half_up_per_group(tmp_path):
    rows=import_report(report_file(tmp_path,['0.1','0.2','0.005']))
    assert rows[0]['commission'] == Decimal('0.31')
    assert isinstance(rows[0]['commission'],Decimal)
    assert rows[0]['rpm_commission'] == Decimal('0.10')
    assert prepare_report(report_file(tmp_path,['0.1','0.2','0.005'])).commission == Decimal('0.31')


@pytest.mark.parametrize('value',[float('nan'),float('inf'),float('-inf')])
def test_manual_metrics_and_product_results_reject_non_finite_money(tmp_path,value):
    from douyinhehe.affiliate import Metrics
    from douyinhehe.core import Store
    with pytest.raises(ValueError):
        Metrics(100,10,1,value).as_dict()
    store=Store(tmp_path/'state.db')
    product=store.save_product('Product','niche','https://shop.test/item')
    with pytest.raises(ValueError):
        store.record_results(product,10,1,value)
