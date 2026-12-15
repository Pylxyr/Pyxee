import unittest
from scripts.sync_innertube_clients import compare


class Sync(unittest.TestCase):
    def test_never_executes_upstream(self):
        source = """raise SystemExit()
INNERTUBE_CLIENTS = {"tv": {"INNERTUBE_CONTEXT":{"client":
    {"clientName":"TV", "clientVersion":"2"}}, "INNERTUBE_CONTEXT_CLIENT_NAME": 7}}
"""
        rust = 'key: "TV", version: "2", id: "7", javascript: true, }'
        self.assertEqual(list(compare(source, rust, {"tv"})), [])
        self.assertEqual(list(compare(source.replace('"2"', '"3"'), rust, {"tv"})), ["tv version differs"])
