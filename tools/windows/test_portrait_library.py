"""Synthetic local portrait library coverage; no proprietary client or images."""
import importlib.util
from pathlib import Path
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location("portrait_library", Path(__file__).with_name("portrait_library.py"))
lib = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(lib)
JPG = b"\xff\xd8\xffsynthetic\xff\xd9"
PNG = b"\x89PNG\r\n\x1a\nsyntheticIEND\xaeB\x60\x82"


class PortraitTests(unittest.TestCase):
    def test_matching_and_safe_routes(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "3020089_128.jpg").write_bytes(JPG)
            (root / "3020090.png").write_bytes(PNG)
            (root / "3020091.jpg").write_bytes(b"invalid")
            (root / "9999999.jpg").write_bytes(JPG)
            (root / "3020092").mkdir()
            (root / "3020092/64.jpg").write_bytes(JPG)
            library = lib.Library(root, {3020089, 3020090, 3020091, 3020092})
            self.assertEqual(library.stats["agents"], 3)
            self.assertEqual(library.stats["missing_agents"], 1)
            self.assertEqual(lib.resolve_request(library, "/Character/3020089_128.jpg"), ("jpg", JPG))
            self.assertEqual(lib.resolve_request(library, "/characters/3020090/portrait?size=256"), ("png", PNG))
            self.assertEqual(lib.resolve_request(library, "/Character/3020092_64.jpg"), ("jpg", JPG))
            for path in ("/Character/9999999_128.jpg", "/Character/3020090_256.jpg",
                         "/Character/3020089_64.jpg", "/../3020089_128.jpg",
                         "/characters/3020089/portrait?size=128&size=64",
                         "http://evil.invalid/Character/3020089_128.jpg"):
                self.assertIsNone(lib.resolve_request(library, path), path)

    def test_duplicate_ids_are_not_silently_overwritten(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for folder in ("a", "b"):
                (root / folder).mkdir()
                (root / folder / "3020089_128.jpg").write_bytes(JPG)
            library = lib.Library(root, {3020089})
            self.assertEqual(library.stats["duplicate"], 1)
            self.assertIsNone(library.find(3020089, 128, ("jpg",)))

    def test_launcher_service_lifecycle_and_exclusive_port(self):
        import http.client
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "3020089_128.jpg").write_bytes(JPG)
            library = lib.Library(root, {3020089})
            service = lib.PortraitService(library, 0)
            try:
                self.assertEqual(service.server.server_address[0], "127.0.0.1")
                self.assertTrue(service.alive())
                with self.assertRaises(OSError):
                    lib.PortraitService(library, service.port)
                conn = http.client.HTTPConnection("127.0.0.1", service.port, timeout=3)
                try:
                    conn.request("GET", "/Character/3020089_128.jpg")
                    response = conn.getresponse()
                    self.assertEqual(response.status, 200)
                    self.assertEqual(response.read(), JPG)
                    conn.request("GET", "/Character/9999999_128.jpg")
                    response = conn.getresponse()
                    self.assertEqual(response.status, 404)
                    response.read()
                finally:
                    conn.close()
            finally:
                service.stop()
                service.thread.join(7)
            self.assertFalse(service.alive())
            self.assertIsNone(service.failure)

    def test_owned_players_are_world_scoped(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            world = root / "world.dat"
            world.write_text("eve-offline-world 2\ncharacter\t90000001\t1000\t42\tPilot\ncharacter\t90000002\t1001\t-\tUnowned\n", encoding="utf-8")
            (root / "90000001_256.jpg").write_bytes(JPG)
            (root / "90000002_256.jpg").write_bytes(JPG)
            (root / "3020089_128.jpg").write_bytes(JPG)
            library = lib.Library(root, {3020089}, lib.player_ids(world))
            self.assertEqual(library.stats["agents"], 1)
            self.assertEqual(library.stats["players"], 1)
            self.assertEqual(library.find(90000001, 256, ("jpg",)), ("jpg", JPG))
            self.assertIsNone(library.find(90000002, 256, ("jpg",)))
            self.assertIsNone(lib.Library(root, {3020089}).find(90000001, 256, ("jpg",)))
            self.assertEqual(lib.player_ids(root / "not-created.dat"), set())

    def test_bundle_ids(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "agents").mkdir()
            (root / "agents/agents.tsv").write_text("#agent_id\tlevel\n3020089\t1\n", encoding="utf-8")
            self.assertEqual(lib.agent_ids(root), {3020089})


if __name__ == "__main__":
    unittest.main()
