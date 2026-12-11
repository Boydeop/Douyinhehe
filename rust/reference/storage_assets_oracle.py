"""Transparent AssetRef.from_dict oracle: no file read or fixture mutation."""
from douyinhehe.assets import AssetRef


def normalize_asset(value: dict) -> dict:
    return AssetRef.from_dict(value).to_dict()


if __name__ == '__main__':
    import json
    import sys
    from pathlib import Path
    valid={'id':'id','path':'/tmp/douyin-storage-reference-asset.wav','sha256':'a'*64,'version':1}
    cases=[valid]+[{key:value for key,value in valid.items() if key!=missing} for missing in ('sha256','version','id','path')]
    for version in (True,False,None,1.9,2.99,0.9,-0.9,-1,0,'2','+2','  ٢_٣  ','1.0','bad','1__2',[],{},10**100):
        cases.append(valid|{'version':version})
    for identity in (None,True,12,1.0,{},['x',"a'b"]):cases.append(valid|{'id':identity})
    for path in ('~/asset.wav','../relative.wav',None,True,12,{}):cases.append(valid|{'path':path})
    for digest in (None,True,12,'A'*64,'a'*63,'g'*64):cases.append(valid|{'sha256':digest})
    cases.extend((None,[],True,'bad',{}))
    captured=[]
    for value in cases:
        try: expected={'ok':normalize_asset(value)}
        except Exception as error:expected={'error':{'kind':type(error).__name__,'message':str(error)}}
        captured.append({'working_directory':str(Path.cwd()),'input':value,'expected':expected})
    Path(sys.argv[1]).write_text(json.dumps(captured,ensure_ascii=False,indent=2))
