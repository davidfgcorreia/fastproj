from sqlmodel import Session, select

from app.models import Card, Event


def find_card(session: Session, card_id: int) -> Card | None:
    return session.exec(select(Card).where(Card.id == card_id)).first()


def record(session: Session, text: str) -> None:
    event = Event(text=text)
    session.add(event)
    session.commit()
