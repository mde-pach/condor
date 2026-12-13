from django.urls import include, path

urlpatterns = [path("api/", include("config.urls.api"))]
handler500 = "app.views.server_error"
