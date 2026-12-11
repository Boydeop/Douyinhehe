"""Transparent value boundary for original Postiz contracts and Qt schema forms.

It records exception class/message and partial receipt evidence, not just success
or a thrown type. No replacement behavior is implemented here.
"""
from douyinhehe.publisher import validate_postiz_url
from douyinhehe.postiz_contracts import parse_created_posts


def contract(value: dict) -> dict:
    try:
        operation = value['op']
        if operation == 'url':
            result = validate_postiz_url(value['value'])
        elif operation == 'receipt':
            result = parse_created_posts(value['body'], set(value['expected']))
        elif operation == 'submission':
            result = _submission(value)
        elif operation == 'gemini':
            result = _gemini(value)
        elif operation == 'form':
            from PySide6.QtWidgets import QApplication, QComboBox, QCheckBox, QDoubleSpinBox, QPlainTextEdit
            from douyinhehe.channel_settings import SettingsForm
            application = QApplication.instance() or QApplication([])
            form = SettingsForm(value['schema'], value.get('error', ''))
            for name in value.get('enabled', []):
                form.controls[name].enabled.setChecked(True)
            for name, item in value.get('values', {}).items():
                control = form.controls[name].control
                if isinstance(control, QComboBox):
                    control.setCurrentIndex(control.findData(item))
                elif isinstance(control, QCheckBox):
                    control.setChecked(item)
                elif isinstance(control, QDoubleSpinBox):
                    control.setValue(item)
                elif isinstance(control, QPlainTextEdit):
                    control.setPlainText(item)
                else:
                    control.setText(item)
            result = form.values()
            form.deleteLater()
        else:
            error = ValueError('Unknown contract operation')
            return {'ok': False, 'type': type(error).__name__, 'message': str(error), 'posts': []}
        return {'ok': True, 'value': result}
    except Exception as error:
        return {'ok': False, 'type': type(error).__name__, 'message': str(error), 'posts': getattr(error, 'posts', [])}


def _gemini(value):
    from pathlib import Path
    from tempfile import TemporaryDirectory
    from types import SimpleNamespace
    from unittest.mock import patch
    from douyinhehe.subtitles import Caption, write_srt, parse_srt, translate_srt

    class Cache:
        def __init__(self):
            self.values = value.get('cache', {}).copy()
        def cache_get(self, key):
            return self.values.get(key)
        def cache_set(self, key, text):
            self.values[key] = text

    calls = []
    responses = iter(value['responses'])
    def generate_content(model, contents):
        calls.append({'model': model, 'contents': contents})
        response = next(responses)
        if isinstance(response, dict) and 'error' in response:
            name = 'ServerError' if response['error'] >= 500 else 'ClientError'
            raise type(name, (Exception,), {})('synthetic')
        return SimpleNamespace(text=response)
    client = SimpleNamespace(models=SimpleNamespace(generate_content=generate_content), close=lambda: None)
    store = Cache()
    with TemporaryDirectory(prefix='douyin-integration-oracle-') as folder:
        source, target = Path(folder)/'source.srt', Path(folder)/'target.srt'
        write_srt([Caption(row['start_end'], row['text']) for row in value['entries']], source)
        with patch('google.genai.Client', return_value=client):
            translate_srt(source, target, store, api_key='synthetic', model_name=value.get('model','explicit-model'),
                confirmed_free_tier=value.get('confirmed',True), glossary=value.get('glossary'),
                context=value.get('context',''), review=value.get('review',False))
        captions = [{'start_end':row.start_end,'text':row.text} for row in parse_srt(target.read_text())]
        return {'captions':captions,'calls':calls,'cache':store.values}


def _submission(value):
    """Fault the store boundary while running the unchanged submission function."""
    import json
    from types import SimpleNamespace
    from pathlib import Path
    from douyinhehe.submissions import submit_request
    from douyinhehe.postiz_contracts import parse_created_posts
    from douyinhehe.submissions import ReconciliationRequired

    class Store:
        def __init__(self):
            self.row = None
            self.writes = []
        def begin_submission(self, key, request):
            if self.row is not None:
                return self.row.copy(), False
            self.row = {'id':'submission','owner_token':'owner','status':'sending','receipt_json':'{}'}
            return self.row.copy(), True
        def heartbeat_submission(self, identifier, token):
            return token == 'owner'
        def update_submission(self, identifier, status, receipt, error='', *, owner_token):
            self.writes.append({'id':identifier,'status':status,'receipt':json.loads(json.dumps(receipt)),
                                'error':error,'owner_token':owner_token})
            if status == 'accepted' and value.get('fail_accepted', False):
                raise OSError('database is locked')
            if status == 'unknown' and value.get('lose_owner', False):
                raise ReconciliationRequired('Lượt gửi đã hết quyền sở hữu.')
            assert owner_token == 'owner'
            self.row.update(status=status, receipt_json=json.dumps(receipt))

    calls = []
    class Client:
        def schedule(self, *args, on_uploaded, verify_asset):
            calls.append('upload')
            on_uploaded({'id':'media','path':'uploaded'})
            verify_asset()
            calls.append('posts')
            posts = parse_created_posts(value['body'], set(value['expected']))
            return {'provider_ids':[row['post_id'] for row in posts], 'provider_posts':posts}
    request = SimpleNamespace(key='fixture-key', to_dict=lambda: {},
        asset=SimpleNamespace(path=Path('fixture.mp4'), verify=lambda: None),
        scheduled_at='2099-01-01T00:00:00.000Z',
        integrations=[{'id':identifier} for identifier in value['expected']], caption='caption')
    store = Store()
    def attempt():
        try:
            return {'ok':True,'receipt':submit_request(store, Client(), request)}
        except Exception as error:
            return {'ok':False,'type':type(error).__name__,'message':str(error)}
    first = attempt()
    retry = attempt()
    return {'first':first,'retry':retry,'writes':store.writes,'status':store.row['status'],'calls':calls}
