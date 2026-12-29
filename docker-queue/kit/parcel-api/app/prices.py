"""What a parcel costs, in cents."""


def price(grams):
    return 500 if grams <= 1000 else 900
