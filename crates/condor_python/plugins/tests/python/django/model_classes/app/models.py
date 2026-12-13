# No code names these models: Django reaches them through the app registry.
from django.contrib.auth.models import AbstractUser
from django.db import models


class Line(models.Model):
    label = models.CharField(max_length=100)


class Timestamped(models.Model):
    created = models.DateTimeField(auto_now_add=True)

    class Meta:
        abstract = True


class Invoice(Timestamped):
    number = models.IntegerField()


class User(AbstractUser):
    pass


class Totals:  # dead: Totals
    pass
