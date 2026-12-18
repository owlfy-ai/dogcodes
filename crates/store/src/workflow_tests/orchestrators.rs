//! Drive the production adapters through a deterministic local peer. No logins,
//! project files or model usage. The peer checks the actual wire and launch flags.
use super::*;
use serde_json::json;
use std::os::unix::fs::PermissionsExt;

const SCRIPT: &str = r"#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
agent=Path(__file__).name
args=sys.argv[1:]
if agent=='antigravity' and args==['models']:
 print('chosen-low\tChosen (Low)')
 sys.exit(0)
def arg(name):return args[args.index(name)+1]
def out(x):print(json.dumps(x),flush=True)
def result(x):out(dict(jsonrpc='2.0',id=req['id'],result=x))
def update(x):out(dict(jsonrpc='2.0',method='session/update',params=dict(sessionId='isolated',update=x)))
def option(key,current,values):
 return dict(id=key,category=key,type='select',name=key,currentValue=current,options=[dict(value=v,name=v) for v in values])
model,effort,permission='first','high','auto'
name='dogcodes-orchestrator'
mode=name if ('--agent' in args and agent=='kiro') or os.getenv('OPENCODE_CONFIG') else 'default'
def catalog():
 opts=[option('model',model,['first','chosen']),option('thought_level',effort,['low','high'])]
 if agent=='minimax-code':opts.append(option('permissionMode',permission,['auto','default']))
 if agent=='muse':opts.append(option('mode',permission,['onRequest','denyUnmatched','promptUnmatched','allowAll']))
 return dict(configOptions=opts,modes=dict(currentModeId=mode,availableModes=[dict(id=mode,name=mode)]))
def answer(text):
 assert not any('SECRET_PERSONA' in s for s in args)
 if agent=='muse':
  assert args[0]=='acp' and arg('--preset')=='empty' and '--trust-workspace' not in args
  assert all(k in args for k in ['--disable-shell','--disable-write','--no-session-log','--disable-request-user-input'])
  assert permission=='denyUnmatched' and 'SECRET_PERSONA' in text and os.getenv('MUSE_NO_AUTO_UPDATE')=='1'
  text=text.split('DogCodes request JSON:\n',1)[1]
 elif agent.startswith('qoder'):
  assert arg('--tools')=='' and '--strict-mcp-config' in args
  assert json.loads(arg('--settings'))['disableAllHooks']
  assert 'SECRET_PERSONA' in text
  text=text.split('DogCodes request JSON:\n',1)[1]
 elif agent=='kiro':
  assert arg('--agent-engine')=='v2' and arg('--agent')==name
  assert arg('--model')=='chosen' and arg('--effort')=='low'
  cfg=json.loads(Path('.kiro/agents/'+name+'.json').read_text())
  assert 'SECRET_PERSONA' in cfg['prompt'] and cfg['tools']==[] and not cfg['includeMcpJson']
 elif agent=='deepseek-harness':
  plugins={entry['id']:entry for entry in json.loads(Path(arg('--patch')).read_text())}
  assert 'SECRET_PERSONA' in plugins['system-prompt']['config']['personaPrefix']
  assert all(plugins[id]['disabled'] for id in ['tool-fs','tool-subagent','mcp-resources','tool-bash'])
 elif agent=='opencode':
  cfg=json.loads(Path(os.environ['OPENCODE_CONFIG']).read_text())
  assert cfg['permission']['*']=='deny' and 'SECRET_PERSONA' in cfg['agent'][name]['prompt']
 elif agent=='kimi':
  assert 'SECRET_PERSONA' in Path('.kimi-code/agents/agent.md').read_text()
 elif agent=='antigravity':
  assert '--sandbox' in args and 'SECRET_PERSONA' in Path('.agents/agents/'+name+'.md').read_text()
 else:
  if agent=='minimax-code':assert permission=='default' and '--no-ptc' in args
  if agent=='codebuddy':assert '--no-session-persistence' in args and arg('--tools')==''
  assert 'SECRET_PERSONA' in Path(arg('--system-prompt-file')).read_text()
 data=json.loads(text)
 if data['user']=='block':
  update(dict(sessionUpdate='tool_call',toolCallId='denied',title='Prohibited tool',status='pending'))
  return 'ignored'
 if data['user']=='ask':
  out(dict(jsonrpc='2.0',id=999,method='session/request_permission',params=dict(sessionId='isolated',
      toolCall=dict(toolCallId='denied',title='Denied'),options=[dict(optionId='go',name='Approve',kind='allow_once')])))
  return 'ignored'
 key=data['agents'][0]['key']
 if not data['toolResults']:return json.dumps(dict(tool='list_models',arguments=dict(agents=[key])))
 assert 'chosen' in [m['id'] for m in data['toolResults'][0]['result'][key]]
 return json.dumps(dict(answer='RESULT-251'))
if agent=='grok' and '-p' in args:
 assert arg('--tools')=='' and arg('--deny')=='*' and arg('--max-turns')=='1'
 assert arg('--model')=='chosen' and arg('--reasoning-effort')=='low'
 out(dict(text=answer(sys.stdin.read()),stopReason='end_turn'))
 sys.exit(0)
for line in sys.stdin:
 req=json.loads(line)
 if 'method' not in req:continue
 m=req['method'];p=req.get('params',{})
 if 'id' not in req:continue
 if m=='initialize':result(dict(protocolVersion=1,agentCapabilities={},authMethods=[]))
 elif m=='session/new':
  assert not p.get('mcpServers')
  result(dict(sessionId='isolated',**catalog()))
 elif m=='session/set_config_option':
  if p['configId'] in ('permissionMode','mode'):permission=p['value']
  if p['configId']=='model':model=p['value']
  if p['configId']=='thought_level':effort=p['value']
  result(catalog())
 elif m=='session/prompt':
  assert (model,effort)==('chosen','low')
  text=answer(p['prompt'][0]['text'])
  update(dict(sessionUpdate='agent_message_chunk',content=dict(type='text',text=text)))
  result(dict(stopReason='end_turn'))
 else:result({})
";

#[tokio::test]
async fn bot_drivers_use_private_sessions_and_complete_the_core_tool_loop() {
    for manifest in agent_registry::BUILTIN_MANIFESTS {
        let manifest = agent_registry::ProviderManifest::parse_toml(manifest).unwrap();
        let provider = manifest.id.as_str();
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join(provider);
        std::fs::write(&path, SCRIPT).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        let ex = executor(provider);
        let driver = local_bot_driver(
            provider,
            path,
            "9.0.0".into(),
            Some(root.path().join("zcode.cjs")),
        )
        .await;
        let store = Arc::new(SqliteStore::open_in_memory().unwrap());
        let core = Arc::new(Core::new(store.clone()));
        register(&core, store.as_ref(), driver.clone()).await;
        assert!(driver.supports_orchestrator(), "{provider}");
        assert_eq!(
            bot(&core, json!({"action":"runtimes"})).await.unwrap()["choices"],
            json!([ex])
        );
        // Native protocols have separate driver-level fixtures.
        if matches!(provider, "zcode" | "pi" | "codex" | "claude-code") {
            continue;
        }
        let profile = json!({"name":"Milo","persona":"SECRET_PERSONA","systemPrompt":"","executor":ex,"model":"chosen","thinking":"low","learn":false,"recall":false});
        bot(
            &core,
            json!({"action":"save","profile":profile,"version":0}),
        )
        .await
        .unwrap_or_else(|error| panic!("{provider} failed to save: {error:?}"));
        for text in ["catalog", "block", "ask"] {
            if text != "catalog" && provider == "grok" {
                continue;
            }
            bot(&core,json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":1,"text":text})).await.unwrap();
            let inbox = wait_bot(&core).await;
            let response = &inbox["items"][0]["data"]["response"];
            if text == "catalog" {
                assert_eq!(response["text"], "RESULT-251", "{provider} {response}");
                assert_eq!(response["orchestrator"], provider);
                assert_eq!(response["tools"], json!(["list_models"]));
            } else {
                assert_eq!(
                    response["error"], "unavailable",
                    "{provider} {text} {response}"
                );
            }
        }
        assert!(core.bootstrap().await.unwrap().tasks.is_empty());
    }
}
