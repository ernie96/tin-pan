"""Tin Pan 2's key guide: "More you can do", from Tin Pan 1's text, changed where Tin Pan 2 works differently."""
import json

known = json.load(open("TinPan/Localization/translations.json", encoding="utf-8"))

START = "Song menu: Not interested asks Suno to suggest fewer songs like it."
# Playlists are lists in the Library tab now, not a tab of their own.
PLAYLISTS = [
    ("On the Playlists tab the Applications key adds", "On a playlist in the Library's lists, the Applications key adds"),
    ("În fila Liste de redare, tasta Aplicații adaugă", "Pe o listă de redare din listele Bibliotecii, tasta Aplicații adaugă"),
    ("На вкладці «Плейлисти» клавіша контекстного меню додає", "На плейлисті у списках Бібліотеки клавіша контекстного меню додає"),
    ("En la pestaña Listas, la tecla de aplicaciones añade", "Sobre una lista tuya en las listas de la Biblioteca, la tecla de aplicaciones añade"),
]
CREATOR = [
    "Discover menu, Find a creator: type a handle or paste a link, and that creator's songs open as a list in the Discover tab, newest first. On that list, the Applications key has About this creator.",
    "Meniul Descoperă, Găsește un creator: scrie un nume sau lipește un link, iar melodiile acelui creator se deschid ca listă în fila Descoperă, cele mai noi întâi. Pe acea listă, tasta Aplicații are Despre acest creator.",
    "Меню «Відкриття», «Знайти автора»: введіть ім’я або вставте посилання, і пісні цього автора відкриються списком у вкладці Відкриття, спершу найновіші. На цьому списку клавіша контекстного меню має «Про цього автора».",
    "Menú Descubrir, Buscar un creador: escribe un nombre o pega un enlace, y las canciones de ese creador se abren como lista en la pestaña Descubrir, primero las más nuevas. En esa lista, la tecla de aplicaciones tiene Sobre este creador.",
]


def more():
    """Tin Pan 1's three lines: the first as it is, the second with the playlists' new place, and the third
    (how songs play, which the Playing section says) replaced by Find a creator."""
    done = next((k for k in known if k.startswith(START) and CREATOR[0] in k), None)
    if done:
        # Merged already (a rerun).
        return done, known[done]
    old = next(k for k in known if k.startswith(START) and PLAYLISTS[0][0] in k)
    texts = []
    for text, (was, now), creator in zip([old] + known[old], PLAYLISTS, CREATOR):
        first, second, third = text.split("\n")
        assert second.count(was) == 1, was
        texts.append("\n".join([first, second.replace(was, now), creator]))
    return texts[0], texts[1:]


T = dict([more()])
