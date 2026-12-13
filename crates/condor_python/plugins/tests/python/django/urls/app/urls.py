from django.urls import path

from app import views

app_name = "app"
urlpatterns = [path("", views.index)]
handler404 = views.not_found
prefix = "app/"  # dead: prefix
