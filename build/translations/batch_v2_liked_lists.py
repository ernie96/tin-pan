"""Tin Pan 2: Liked songs and Listen history as lists in the Library tab."""
import json

known = json.load(open("TinPan/Localization/translations.json", encoding="utf-8"))

OLD = "The Library's lists are your songs and each of your playlists;"
NEW = "The Library's lists are your songs, the songs you liked, your listen history and each of your playlists;"
SWAPS = [
    ("sunt melodiile tale și fiecare listă de redare;", "sunt melodiile tale, melodiile apreciate, istoricul ascultărilor și fiecare listă de redare;"),
    ("це ваші пісні й кожен ваш плейлист;", "це ваші пісні, вподобані пісні, історія прослуховувань і кожен ваш плейлист;"),
    ("son tus canciones y cada una de tus listas de reproducción;", "son tus canciones, las canciones que te gustan, tu historial de escucha y cada una de tus listas de reproducción;"),
]


def guide():
    """The "Tabs and lists" paragraph with the Library's lists named, its translations changed the same way."""
    done = [k for k in known if NEW in k]
    if done:
        return done[0], known[done[0]]
    keys = [k for k in known if OLD in k]
    assert len(keys) == 1, len(keys)
    texts = []
    for text, (old, new) in zip(known[keys[0]], SWAPS):
        assert text.count(old) == 1, old
        texts.append(text.replace(old, new))
    return keys[0].replace(OLD, NEW), texts


T = dict([guide()])
T.update({
    "Liked songs": ["Melodii apreciate", "Вподобані пісні", "Canciones que te gustan"],
    "You have no liked songs.": ["Nu ai melodii apreciate.", "У вас немає вподобаних пісень.", "No tienes canciones que te gusten."],
})
