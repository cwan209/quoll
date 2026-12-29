import unittest

from app import parcels, store


class Create(unittest.TestCase):
    def test_a_parcel_is_kept(self):
        parcels.create("p1", 300, "Mia")
        self.assertEqual(store.load("p1")["to"], "Mia")
