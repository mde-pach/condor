# A base named Model from another library is not a Django model.
from orm import Model


class Record(Model):  # dead: Record
    pass
