"""Read-only stdio MCP peer for native session discovery tests."""
import json
from pathlib import Path
import sys

tool = sys.argv[2] if len(sys.argv) > 2 else 'device_snapshot'

for line in sys.stdin:
    message = json.loads(line)
    if 'id' not in message:
        continue
    result = {}
    if message['method'] == 'initialize':
        result = {
            'protocolVersion': message['params']['protocolVersion'],
            'capabilities': {'tools': {}},
            'serverInfo': {'name': 'phone-test', 'version': '1'},
        }
    elif message['method'] == 'tools/list':
        result = {'tools': [{
            'name': tool, 'description': 'Inspect the test device',
            'inputSchema': {'type': 'object', 'properties': {}},
        }]}
        Path(sys.argv[1]).touch()
    elif message['method'] == 'tools/call' and message['params']['name'] == tool:
        result = {'content': [{'type': 'text', 'text': 'Test simulator is ready.'}]}
        Path(sys.argv[1]).with_suffix('.called').touch()
    print(json.dumps({'jsonrpc': '2.0', 'id': message['id'], 'result': result}), flush=True)
