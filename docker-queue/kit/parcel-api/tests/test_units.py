import unittest

from app import labels, parcels, prices


class Units(unittest.TestCase):
    def test_price(self):
        self.assertEqual(prices.price(1000), 500)

    def test_label(self):
        self.assertEqual(labels.label(parcels.create("p1", 10, "Mia")), "p1\nMia")
