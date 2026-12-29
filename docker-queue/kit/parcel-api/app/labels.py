"""The text on a parcel's label."""


def label(parcel):
    return f"{parcel['id']}\n{parcel['to']}"
