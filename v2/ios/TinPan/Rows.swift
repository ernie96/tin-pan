import Foundation

/// A row as Tin Pan's own code describes it: its line, and for a song, the song and its actions.
final class Row {
    private(set) var json: Json

    init(_ json: Json) { self.json = json }

    var id: String { json.str("id") }
    var text: String { json.str("text") }
    var isSong: Bool { json.has("clip") }
    var clip: Json { json.obj("clip") ?? [:] }
    var canPlay: Bool { json.bool("can_play") }
    /// The request that opens what the row stands for (a playlist's songs), when it isn't a song.
    var open: Json? { json.obj("open") }
    /// A row to pick once: its list closes when it's picked.
    var once: Bool { json.bool("once") }
    var actions: [Json] { json.list("actions") }

    /// The song changed (liked, renamed): the row shows it, and keeps what only its own list gives it.
    func redraw(_ change: Json) {
        if let drawn = Core.redrawn(json, change) { json = drawn }
    }
}

/// A list on screen. The library is the first; Back closes the others.
final class Screen {
    let title: String
    let request: Json?
    let end: String?
    var rows: [Row] = []
    /// The marked songs' ids, for acting on several at once, as on the desktop.
    var marked: [String] = []
    /// The Up next list, made here from the player's queue rather than read from Suno.
    var isQueue = false
    /// Fetches the list's next page when it has one, then runs what it's given. False when there's none.
    var more: ((@escaping () -> Void) -> Bool)?

    init(title: String, request: Json?, end: String?) {
        self.title = title
        self.request = request
        self.end = end
    }
}
