from fastapi import APIRouter
from sqlmodel import col, func, select

from app import store
from app.deps import SessionDep
from app.models import Card, CardCreate

router = APIRouter(prefix="/cards")


@router.get("/")
def list_cards(session: SessionDep) -> list[Card]:
    return session.exec(select(col(Card.id), func.max(Card.title))).all()


@router.post("/")
def create_card(session: SessionDep, card_in: CardCreate) -> Card:
    card = Card.model_validate(card_in)
    session.add(card)
    store.record(session, card.title)
    return card


@router.delete("/{card_id}")
def delete_card(session: SessionDep, card_id: int) -> None:
    card = store.find_card(session, card_id)
    seen = set()
    seen.add(card_id)
    session.delete(card)
