import importlib.util
from pathlib import Path
import unittest


try:
    import impacket  # noqa: F401
except ModuleNotFoundError:
    impacket = None

if impacket is not None:
    spec = importlib.util.spec_from_file_location(
        "dolphin_smb_fixture", Path(__file__).resolve().parents[1] / "dolphin-smb-fixture.py"
    )
    fixture = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(fixture)


class Entry:
    def __init__(self, data):
        self.data = data

    def getData(self):
        return self.data


class Server:
    def __init__(self):
        self.state = {"ConnectedShares": {1: {}}, "SIDs": {7: [Entry(b"one"), Entry(b"two")]}}

    def getConnectionData(self, _conn_id):
        return self.state

    def setConnectionData(self, _conn_id, state):
        self.state = state


@unittest.skipIf(impacket is None, "the SMB fixture requires Impacket 0.13.1")
class FindNextTests(unittest.TestCase):
    def request(self, count):
        request = fixture.smb.SMBFindNext2_Parameters()
        request["SID"] = 7
        request["SearchCount"] = count
        request["InformationLevel"] = 260
        request["ResumeKey"] = 0
        request["Flags"] = 12
        request["FileName"] = b""
        return request.getData()

    def test_one_entry_requests_return_all_entries_and_end(self):
        server = Server()
        packet = {"Flags2": 0, "Tid": 1}

        def fallback(*_args):
            self.fail("unexpected fallback")

        for expected, end in ((b"one", 0), (b"two", 1)):
            _, response, data, status = fixture.find_next_one(
                fallback, "client", server, packet, self.request(1), b"", 1024
            )
            self.assertEqual((response["SearchCount"], response["EndOfSearch"]), (1, end))
            self.assertEqual((data, status), (expected, fixture.STATUS_SUCCESS))
        self.assertNotIn(7, server.state["SIDs"])

    def test_other_counts_and_short_buffer_use_original_handler(self):
        server = Server()
        packet = {"Flags2": 0, "Tid": 1}
        sentinel = object()

        def fallback(*_args):
            return sentinel

        self.assertIs(
            fixture.find_next_one(fallback, "client", server, packet, self.request(2), b"", 1024),
            sentinel,
        )
        self.assertIs(
            fixture.find_next_one(fallback, "client", server, packet, self.request(1), b"", 3),
            sentinel,
        )
        self.assertEqual(len(server.state["SIDs"][7]), 2)


if __name__ == "__main__":
    unittest.main()
