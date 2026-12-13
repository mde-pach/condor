from django.http import HttpResponse

urlpatterns = []  # dead: urlpatterns


def index(request):
    return HttpResponse(request.path)


def not_found(request, exception):
    return HttpResponse(f"{request.path}: {exception}", status=404)
