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
probe=Path(__file__).with_suffix('.probe').exists()
def ping(argv,name='list_agents',params=None):
 global endpoint
 endpoint=argv
 import socket
 assert argv[0]=='--orchestrator-mcp'
 host,port=argv[1].split(':')
 assert host=='127.0.0.1'
 with socket.create_connection((host,int(port)),timeout=3) as s:
  s.settimeout(90) # match the desktop MCP bridge for tools/call
  query=dict(method='tools/call',id=1,params=dict(name=name,arguments=params or {}))
  s.sendall((json.dumps(dict(token=argv[2],query=query))+'\n').encode())
  result=json.loads(s.makefile().readline())['result']['result']
  assert not result['isError']
  return json.loads(result['content'][0]['text'])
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
  assert args[0]=='acp' and arg('--preset')=='empty' and ('--trust-workspace' in args)==probe
  assert all(k in args for k in ['--disable-shell','--disable-write','--no-session-log','--disable-request-user-input'])
  assert permission=='denyUnmatched' and 'SECRET_PERSONA' in text and os.getenv('MUSE_NO_AUTO_UPDATE')=='1'
  text=text.split('DogCodes request JSON:\n',1)[1]
 elif agent.startswith('qoder'):
  assert arg('--tools')==('WebSearch,WebFetch' if probe else '') and '--strict-mcp-config' in args
  assert json.loads(arg('--settings'))['disableAllHooks']
  assert 'SECRET_PERSONA' in text
  text=text.split('DogCodes request JSON:\n',1)[1]
 elif agent=='kiro':
  assert arg('--agent-engine')=='v2' and arg('--agent')==name
  assert arg('--model')=='chosen' and arg('--effort')=='low'
  cfg=json.loads(Path('.kiro/agents/'+name+'.json').read_text())
  assert 'SECRET_PERSONA' in cfg['prompt'] and cfg['tools']==(['@dogcodes_orchestrator','web_search'] if probe else []) and not cfg['includeMcpJson']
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
  profile=Path('.agents/agents/'+name+'.md').read_text()
  assert '--sandbox' in args and 'SECRET_PERSONA' in profile
  assert ('tools: [search_web]\nexcludeDefaultComponents: true' if 'endpoint' in globals() else 'tools: []\nexcludeDefaultComponents: true') in profile and ('call_mcp_tool' in profile or 'No tools' in profile)
  assert '--dangerously-skip-permissions' not in args
 else:
  if agent=='minimax-code':assert permission=='default' and '--no-ptc' in args
  if agent=='codebuddy':assert '--no-session-persistence' in args and arg('--tools')==('WebSearch,WebFetch' if probe else '')
  assert 'SECRET_PERSONA' in Path(arg('--system-prompt-file')).read_text()
 data=json.loads(text)
 if agent=='grok':
  marker=Path(__file__).with_suffix('.native')
  if data['user']=='follow':
   assert 'conversation' not in data and arg('--resume')==marker.read_text()
  else:
   assert not data['conversation']
   if marker.exists():assert marker.read_text()!=arg('--session-id')
   marker.write_text(arg('--session-id'))
 if agent=='antigravity' and data['user'] in ['status-check','status-permission']:
  if 'endpoint' not in globals():
   assert 'No tools' in profile and data['toolResults'][-1]['call']['tool']=='list_workflows'
   return 'Status from MCP evidence'
  assert 'manage_task' in profile
  ping(endpoint,'list_workflows',dict(projectKey=data['projects'][0]['key']))
  call=dict(toolCallId='native-list',title='manage_task',kind='execute',rawInput=dict(Action='list'))
  if data['user']=='status-permission':
   out(dict(jsonrpc='2.0',id=997,method='session/request_permission',params=dict(sessionId='isolated',
      toolCall=call,options=[dict(optionId='go',name='Approve',kind='allow_once')])))
  else:
   update(dict(**call,sessionUpdate='tool_call',status='pending'))
  return 'ignored'
 if agent=='antigravity' and data['user']=='startup':
  return '⚠ failed to construct executor: failed to resolve components: unknown component'
 if agent=='antigravity' and data['user'] in ['catalog','foreign','persistent']:
  raw=dict(ServerName='other' if data['user']=='foreign' else 'dogcodes_orchestrator', ToolName='list_agents', Arguments={})
  call=dict(toolCallId='planner',title='MCP Tool list_agents',kind='execute',rawInput=raw)
  update(dict(**call,sessionUpdate='tool_call',status='in_progress'))
  update(dict(**call,sessionUpdate='tool_call_update',status='pending'))
  options=[dict(optionId='always',name='Always',kind='allow_always')]
  if data['user']!='persistent':options.append(dict(optionId='once',name='Allow once',kind='allow_once'))
  out(dict(jsonrpc='2.0',id=998,method='session/request_permission',params=dict(sessionId='isolated',toolCall=call,options=options)))
  if data['user']!='catalog':return 'ignored'
  assert json.loads(sys.stdin.readline())['result']['outcome']==dict(outcome='selected',optionId='once')
  update(dict(**call,sessionUpdate='tool_call_update',status='completed'))
 if data['user']=='checkpoint':
  marker=Path(__file__).with_suffix('.checkpoint')
  if not marker.exists():
   argv=server['args']
   ping(argv,'create_plan',dict(projectKey=data['projects'][0]['key'],goal='check'))
   ping(argv,'add_tasks',dict(nodes=[dict(id='a',agent='auto',kind='research',inputs=[],instruction='PRIVATE-NODE')]))
   marker.touch()
   sys.exit(1)
  if 'planDraft' in data:
   assert data['planDraft']['draft']['nodes'][0]['instruction']=='PRIVATE-NODE'
   assert ping(endpoint,'submit_plan')['accepted']
   return 'submitted'
  return 'FRESH'
 if data['user']=='block':
  update(dict(sessionUpdate='tool_call',toolCallId='denied',title='Prohibited tool',status='pending'))
  return 'ignored'
 if data['user']=='ask':
  out(dict(jsonrpc='2.0',id=999,method='session/request_permission',params=dict(sessionId='isolated',
      toolCall=dict(toolCallId='denied',title='Denied'),options=[dict(optionId='go',name='Approve',kind='allow_once')])))
  return 'ignored'
 key=data['agents'][0]['key']
 assert not data['toolResults']
 models=ping(endpoint,'list_models',dict(agents=[key]))
 assert 'chosen' in [m['id'] for m in models[key]]
 return 'RESULT-251'
if agent=='grok' and '-p' in args:
 raw=sys.stdin.read()
 data=json.loads(raw)
 if '--deny' in args and data['user']=='interrupted':
  assert arg('--deny')=='*' and '--allow' not in args and '--resume' not in args
  assert data['toolResults'][-1]['result']['snippets']['README.md']=='MOBILE-483'
  out(dict(type='text',data='MOBILE-483'))
  out(dict(type='end',stopReason='end_turn'))
  sys.exit(0)
 if probe:
  assert arg('--tools')=='web_search,web_fetch' and arg('--permission-mode')=='dontAsk' and arg('--allow')=='mcp__dogcodes_orchestrator__*,web_search,web_fetch'
  home=Path(os.environ['GROK_HOME'])
  assert home.name.startswith('dogcodes-grok-') and home.stat().st_mode & 0o077 == 0
  assert '--trust' not in args and not Path('.grok/config.toml').exists()
  cfg=(home/'config.toml').read_text()
  ping(json.loads(cfg.split('args = ')[1].splitlines()[0]))
  assert '--max-turns' not in args
  if data['user'] in ['worker-one','worker-two']:
   import time
   assert '--resume' not in args and not data.get('conversation')
   Path(__file__).with_suffix('.'+data['user']).touch()
   for _ in range(200):
    if len(list(Path(__file__).parent.glob('grok.worker-*')))==2: break
    time.sleep(.025)
   else: raise AssertionError('serialized planners')
   assert ping(endpoint,'worker_start',dict(projectKey=data['projects'][0]['key'],agent='auto',instruction=data['user']))['accepted']
   out(dict(type='text',data='Assignment accepted'))
   out(dict(type='end',stopReason='end_turn'))
   sys.exit(0)
  if data['user']=='only review':
   assert data['pendingRequests']==[dict(key='r1',goal='hold-alpha')]
   assert ping(endpoint,'supplement_request',dict(key='r1'))['accepted']
   out(dict(type='text',data='Acknowledged'))
   out(dict(type='end',stopReason='end_turn'))
   sys.exit(0)
  if data['user'].startswith('hold-alpha') or data['user']=='side-beta':
   import time
   assert '--resume' not in args
   if data['user']=='hold-alpha':
    out(dict(type='text',data='ALPHA-PENDING'))
    time.sleep(20)
    sys.exit(1)
   if data['user']=='side-beta':
    assert not data.get('conversation') and not data.get('attachments')
    text='BETA-DONE'
   else:
    assert data['user'].endswith('only review') and not data.get('conversation')
    text='ALPHA-UPDATED'
   out(dict(type='text',data=text))
   out(dict(type='end',stopReason='end_turn'))
   sys.exit(0)
  if data['user'] in ['interrupted','draft-break','user-stop','deep-read','deep-action']:
   key=data['projects'][0]['key']
   first=ping(endpoint,'inspect_project',dict(projectKey=key,paths=[]))
   second=ping(endpoint,'inspect_project',dict(projectKey=key,paths=['README.md']))
   assert 'README.md' in first['files'] and 'files' not in second
   if data['user'].startswith('deep-'):
    assert 'remainingReads' not in second
    assert ping(endpoint,'inspect_project',dict(projectKey=key,paths=['README.md']))==second
    paths=['sample'+str(i)+'.md' for i in range(36)]
    assert ping(endpoint,'inspect_project',dict(projectKey=key,paths=paths))['error']=='batch_too_large'
    for idx in range(50 if data['user']=='deep-read' else 12):
     batch=[paths[(idx+j)%36] for j in range(6 if idx<12 else 2)]
     result=ping(endpoint,'inspect_project',dict(projectKey=key,paths=batch))
     assert all(result['snippets'][file].startswith(file) for file in batch)
    if data['user']=='deep-action':
     assert ping(endpoint,'worker_start',dict(projectKey=key,agent='auto',instruction='check'))['accepted']
    out(dict(type='text',data=second['snippets']['README.md']))
    out(dict(type='end',stopReason='end_turn'))
    sys.exit(0)
   if data['user']=='draft-break':ping(endpoint,'create_plan',dict(projectKey=key,goal='check'))
   out(dict(type='text',data='partial only'))
   if data['user']=='user-stop':out(dict(type='end',stopReason='cancelled'))
   sys.exit(0)
 else:assert arg('--tools')=='' and arg('--deny')=='*' and arg('--max-turns')=='1'
 assert arg('--model')=='chosen' and arg('--reasoning-effort')=='low'
 assert arg('--output-format')=='streaming-json'
 text=answer(raw)
 out(dict(type='thought',data='PRIVATE'))
 out(dict(type='text',data=text[:3]))
 if text=='RESULT-251':
  import time
  for i in range(500):
   if Path(__file__).with_suffix('.release').exists():break
   time.sleep(.01)
  else:sys.exit(1)
 out(dict(type='text',data=text[3:]))
 out(dict(type='end',stopReason='end_turn'))
 sys.exit(0)
for line in sys.stdin:
 req=json.loads(line)
 if 'method' not in req:continue
 m=req['method'];p=req.get('params',{})
 if 'id' not in req:continue
 if m=='initialize':result(dict(protocolVersion=1,agentCapabilities={},authMethods=[]))
 elif m=='session/new':
  if probe and p.get('mcpServers'):
   server,=p['mcpServers']
   assert server['name']=='dogcodes_orchestrator'
   if agent in ['codebuddy','workbuddy','qoder','qoder-cn']:
    assert json.loads(Path(arg('--mcp-config')).read_text())['mcpServers'][server['name']]['args']==server['args']
   assert ping(server['args'])[0]['key']
  else:assert not p.get('mcpServers')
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
        assert!(driver.supports_planning_mcp(), "{provider}");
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
        bot(&core,json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":1,"text":"catalog"})).await.unwrap();
        let inbox = wait_bot(&core).await;
        assert_eq!(
            inbox["items"][0]["data"]["response"]["error"], "mcp_unavailable",
            "{provider} {inbox}"
        );
        assert!(core.bootstrap().await.unwrap().tasks.is_empty());
        std::fs::write(root.path().join(format!("{provider}.probe")), "").unwrap();
        let core = Arc::new(
            Arc::try_unwrap(core)
                .unwrap_or_else(|_| panic!("leaked {provider}"))
                .with_history_query_program(std::env::current_exe().unwrap()),
        );
        let mut cases = vec!["catalog", "block", "ask"];
        if provider == "antigravity" {
            test_plan(&core, root.path().to_str().unwrap()).await;
            cases.extend([
                "startup",
                "foreign",
                "persistent",
                "status-check",
                "status-permission",
            ]);
        }
        for text in cases {
            if text != "catalog" && provider == "grok" {
                continue;
            }
            bot(&core,json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":1,"text":text})).await.unwrap();
            if provider == "grok" {
                // The peer will not finish until the first delta has crossed
                // the same incremental inbox boundary used by BotHome.
                tokio::time::timeout(std::time::Duration::from_secs(10), async {
                    let mut cursor = 0;
                    loop {
                        let page = bot(&core, json!({"action":"inbox","after":cursor}))
                            .await
                            .unwrap();
                        assert_eq!(page["pending"], true, "{page}");
                        assert!(!page.to_string().contains("PRIVATE"));
                        cursor = page["cursor"].as_u64().unwrap();
                        if page["stream"]["text"] == "RES" {
                            assert_eq!(page["stream"]["orchestrator"], "grok");
                            std::fs::write(root.path().join("grok.release"), "").unwrap();
                            break;
                        }
                        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                    }
                })
                .await
                .unwrap();
            }
            let inbox = wait_bot(&core).await;
            assert!(inbox.get("stream").is_none());
            let response = &inbox["items"][0]["data"]["response"];
            if text == "catalog" {
                assert_eq!(response["text"], "RESULT-251", "{provider} {response}");
                assert_eq!(response["orchestrator"], provider);
                assert_eq!(response["tools"], json!(["list_models"]));
                assert_eq!(
                    response["planningTools"],
                    json!(["list_agents", "list_models"]),
                    "{provider}"
                );
            } else if matches!(text, "status-check" | "status-permission") {
                let result = bot(
                    &core,
                    json!({"action":"mention_result",
                    "requestId":inbox["items"][0]["data"]["requestId"]}),
                )
                .await
                .unwrap();
                assert_eq!(result["question"], text);
                assert_eq!(result["pending"], false);
                assert_eq!(
                    result["response"]["text"], "Status from MCP evidence",
                    "{response}"
                );
                assert_eq!(result["response"]["action"], false);
                assert_eq!(response["tools"], json!(["list_workflows"]));
                assert_eq!(response["inferences"], 2);
                assert_eq!(response["recovered"], true);
                assert!(response.get("dispatch").is_none());
            } else if text == "startup" {
                assert_eq!(response["error"], "mcp_unavailable", "{response}");
                assert!(response.get("text").is_none());
            } else {
                assert_eq!(
                    response["error"], "unavailable",
                    "{provider} {text} {response}"
                );
            }
        }
        if provider == "grok" {
            for text in ["follow", "fresh"] {
                if text == "fresh" {
                    bot(
                        &core,
                        json!({"action":"reset","requestId":agent_domain::CommandId::new()}),
                    )
                    .await
                    .unwrap();
                }
                bot(&core,json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":1,"text":text})).await.unwrap();
                let page = wait_bot(&core).await;
                let reply = &page["items"][0]["data"]["response"];
                assert_eq!(reply["text"], "RESULT-251", "{page}");
                assert_eq!(reply["reusedSession"], text == "follow");
                assert_eq!(reply["inferences"], 1);
            }
            let project = tempfile::tempdir().unwrap();
            std::fs::write(project.path().join("README.md"), "MOBILE-483").unwrap();
            for i in 0..36 {
                let path = format!("sample{i}.md");
                std::fs::write(
                    project.path().join(&path),
                    format!("{path} {}", "sample text ".repeat(360)),
                )
                .unwrap();
            }
            test_plan(&core, project.path().to_str().unwrap()).await;
            for text in [
                "interrupted",
                "user-stop",
                "draft-break",
                "deep-read",
                "deep-action",
            ] {
                if text == "deep-action" {
                    // Reads so far left no task behind. This one starts its own.
                    assert!(core.bootstrap().await.unwrap().tasks.is_empty());
                }
                let send = json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":1,"text":text});
                bot(&core, send.clone()).await.unwrap();
                let page = wait_bot(&core).await;
                let reply = bot_reply(&page);
                if text == "deep-action" {
                    assert!(reply["dispatch"]["plan"].is_object(), "{reply}");
                    assert_eq!(reply["autoStart"], true, "{reply}");
                    continue;
                }
                assert!(reply.get("dispatch").is_none());
                assert!(!reply.to_string().contains("partial only"));
                if text == "interrupted" {
                    assert_eq!(reply["text"], "MOBILE-483", "{reply}");
                    assert_eq!(reply["inferences"], 2);
                    assert_eq!(reply["recovered"], true);
                    bot(&core, send).await.unwrap();
                } else if text == "deep-read" {
                    assert_eq!(reply["text"], "MOBILE-483", "{reply}");
                    assert_eq!(reply["inferences"], 1);
                    assert!(reply["tools"].as_array().unwrap().len() > 48);
                } else {
                    assert_eq!(reply["inferences"], 1, "{reply}");
                    assert!(reply["error"].is_string());
                }
            }
        }
        if provider == "muse" {
            let project = tempfile::tempdir().unwrap();
            test_plan(&core, project.path().to_str().unwrap()).await;
            for expected in [None, Some("RESTORED"), Some("FRESH")] {
                let send = json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":1,"text":"checkpoint"});
                bot(&core, send.clone()).await.unwrap();
                bot(&core, send).await.unwrap();
                let inbox = wait_bot(&core).await;
                let answer = bot_reply(&inbox);
                if expected == Some("RESTORED") {
                    assert!(answer["dispatch"].is_object(), "{inbox}");
                } else if let Some(expected) = expected {
                    assert_eq!(answer["text"], expected, "{inbox}");
                } else {
                    assert!(answer["error"].is_string());
                    let entries = inbox["items"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter(|e| e["event"] == "bot.plan")
                        .collect::<Vec<_>>();
                    assert_eq!(entries.len(), 2, "{inbox}");
                    assert_eq!(entries[0]["data"]["nodes"][0]["id"], "a");
                    assert!(!inbox.to_string().contains("PRIVATE-NODE"));
                }
            }
        }
        assert!(core.bootstrap().await.unwrap().tasks.is_empty());
    }
}

#[tokio::test]
async fn bot_overlapping_requests_can_be_supplemented_without_replaying_other_work() {
    overlapping_requests(false).await;
}

#[tokio::test]
async fn bot_overlapping_requests_routed_by_the_main_agent() {
    overlapping_requests(true).await;
}

async fn overlapping_requests(natural: bool) {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("grok");
    std::fs::write(&path, SCRIPT).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::write(path.with_extension("probe"), "").unwrap();
    let driver = local_bot_driver("grok", path, "9.0.0".into(), None).await;
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core = Arc::new(
        Core::new(store.clone()).with_history_query_program(std::env::current_exe().unwrap()),
    );
    register(&core, store.as_ref(), driver).await;
    let profile = json!({"name":"Milo","persona":"","systemPrompt":"","executor":executor("grok"),"model":"chosen","thinking":"low","learn":false,"recall":false});
    bot(
        &core,
        json!({"action":"save","profile":profile,"version":0}),
    )
    .await
    .unwrap();
    let send = |text: &str| json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":1,"text":text});
    let first = send("hold-alpha");
    bot(&core, first.clone()).await.unwrap();
    for phase in 0..2 {
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let page = bot(&core, json!({"action":"inbox"})).await.unwrap();
                assert_eq!(page["pending"], true, "{page}");
                if page["stream"]["text"] == "ALPHA-PENDING"
                    && (phase == 0 || page["items"][0]["data"]["response"]["text"] == "BETA-DONE")
                {
                    assert_eq!(page["activeRequests"], json!([first["requestId"]]));
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap();
        if phase == 0 {
            // Reading settings during a real pending turn must not alter the
            // reply. Profile changes remain exclusive until it completes.
            let library = bot(&core, json!({"action":"library"})).await.unwrap();
            assert_eq!(library["skills"], json!([]));
            let err = bot(
                &core,
                json!({"action":"save","profile":profile,"version":1}),
            )
            .await
            .unwrap_err();
            assert!(err.to_string().contains("bot replying"), "{err}");
            assert!(
                bot(
                    &core,
                    json!({"action":"reset","requestId":agent_domain::CommandId::new()})
                )
                .await
                .is_err()
            );
            let mut other = send("side-beta");
            if !natural {
                other["independent"] = json!(true);
            }
            bot(&core, other).await.unwrap();
        }
    }
    let mut update = send("only review");
    if !natural {
        update["supplementTo"] = first["requestId"].clone();
    }
    bot(&core, update.clone()).await.unwrap();
    bot(&core, update.clone()).await.unwrap();
    let page = wait_bot(&core).await;
    assert_eq!(
        page["items"][0]["data"]["response"]["text"], "ALPHA-UPDATED",
        "{page}"
    );
    assert_eq!(page["items"][1]["data"]["text"], "only review");
    assert_eq!(
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["event"] == "bot.reply")
            .count(),
        2
    );
    if natural {
        assert_eq!(page["items"][0]["data"]["supplementTo"], first["requestId"]);
        return;
    }
    update["requestId"] = json!(agent_domain::CommandId::new());
    assert!(bot(&core, update).await.is_err());

    // Both real MCP listeners must be reachable before either planner
    // submits its assignment. Each plan must launch its own workflow.
    let project = tempfile::tempdir().unwrap();
    test_plan(&core, project.path().to_str().unwrap()).await;
    for text in ["worker-one", "worker-two"] {
        let mut task = send(text);
        task["independent"] = json!(true);
        bot(&core, task).await.unwrap();
    }
    let page = wait_bot(&core).await;
    let mut launched = std::collections::HashSet::new();
    for item in page["items"].as_array().unwrap() {
        let reply = &item["data"]["response"];
        if reply["autoStart"] == true {
            let id: WorkflowId = serde_json::from_value(reply["dispatch"]["id"].clone()).unwrap();
            let workflow = core.workflow(&id).await.unwrap();
            launched.insert(workflow.plan.nodes[0].instruction.clone());
        }
    }
    assert_eq!(
        launched,
        ["worker-one".into(), "worker-two".into()].into(),
        "{page}"
    );
}
