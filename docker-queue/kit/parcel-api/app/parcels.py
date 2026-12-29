"""What can be done with a parcel."""
from app import store


def create(parcel_id, grams, to):
    parcel = {"id": parcel_id, "grams": grams, "to": to, "state": "new"}
    store.save(parcel)
    return parcel
