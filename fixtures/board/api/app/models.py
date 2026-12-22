from sqlalchemy.orm import DeclarativeBase
from sqlmodel import Field, SQLModel


class Card(SQLModel, table=True):
    id: int = Field(primary_key=True)
    title: str


class CardCreate(SQLModel):
    title: str


class Base(DeclarativeBase):
    pass


class Event(Base):
    __tablename__ = "audit_events"
