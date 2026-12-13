import sys,json,types
sys.path.insert(0,'src')
from douyinhehe.submissions import submit_request
class Store:
 def __init__(self):self.writes=[]
 def begin_submission(self,*a):return {'id':'s','owner_token':'t'},True
 def heartbeat_submission(self,*a):return True
 def update_submission(self,id,status,receipt,*args,**kw):
  self.writes.append({'status':status,'receipt':json.loads(json.dumps(receipt))})
  if status=='accepted':raise OSError('database is locked')
class Client:
 def schedule(self,*a,on_uploaded,verify_asset):
  on_uploaded({'id':'m','path':'p'});verify_asset()
  return {'provider_ids':['remote-p'],'provider_posts':[{'post_id':'remote-p','integration_id':'a'}]}
store=Store()
r=types.SimpleNamespace(key='key',to_dict=lambda:{},asset=types.SimpleNamespace(path='/tmp/fixture.mp4',verify=lambda:None),scheduled_at='2099-01-01T00:00:00.000Z',integrations=[{'id':'a'}],caption='caption')
try:submit_request(store,Client(),r)
except Exception as e:print(json.dumps({'error':str(e),'writes':store.writes}))
