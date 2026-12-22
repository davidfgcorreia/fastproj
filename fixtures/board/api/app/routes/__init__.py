from fastapi import APIRouter

from . import cards

api_router = APIRouter()
api_router.include_router(cards.router)
