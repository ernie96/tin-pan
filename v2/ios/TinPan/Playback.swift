import AVFoundation
import MediaPlayer
import UIKit

/// What's playing. It lives as long as the app, so songs go on one after another with the app in the background
/// or the screen locked; the lock screen, Control Center and a headset's buttons work too.
///
/// As on the desktop: songs queued in Up next play after the current one, before the list it came from carries
/// on; the song and where it was are kept for Resume; the song's timed lyrics can be read as they're sung; and songs
/// can play slower or faster, or stop by themselves after a while.
enum Playback {
    static let seekSeconds = 10.0
    private static let songFilesKept = 4
    /// Near the end, Resume starts the song over instead of at its last seconds.
    private static let startOverWithin = 15.0
    /// Speech takes a moment to start, so lines are said this much early.
    private static let lyricsLead = 0.15

    private static var player: AVPlayer?
    private static var endObserver: NSObjectProtocol?
    private static var failObserver: NSObjectProtocol?
    private static var timer: Timer?

    /// The song being fetched to play, the list it was asked for from, and whether it's from Up next.
    private static var wanted: Row?
    private static var wantedFrom: Screen?
    private static var wantedQueued = false

    /// The song playing, and the list it's playing from: the next and the previous song are that list's.
    private(set) static var playing: String? {
        didSet {
            guard oldValue != playing else { return }
            playingChanged?()
            stateChanged?()
        }
    }
    /// The main screen's list, shown again when the playing song changes: it can say "playing" after it.
    static var playingChanged: (() -> Void)?
    /// The main screen's line about the song, and its Play or Pause button: another song, or it paused or went on.
    static var stateChanged: (() -> Void)?
    private static var playingRow: Row?
    private static var playingTitle = ""
    /// The playing song's file; nil once it turned out not to play, and was deleted.
    private static var playingFile: URL?
    /// Songs in a row whose files didn't play. After this many, playing stops.
    private static var failures = 0
    private static let failuresInARow = 3
    private static var from: Screen?
    /// The last song played from that list: after Up next's songs, the list goes on from it.
    private static var fromAt: String?
    /// Pages of the list that came while looking for its next song. No more than the desktop's three are read: a song
    /// that has left the list would otherwise have all of it read.
    private static var pagesForNext = 0
    private static let mostPagesForNext = 3
    /// Up next, in order.
    private static var queue: [Row] = []
    /// The song Resume started, and where in it to start.
    private static var resumeAt: (id: String, seconds: Double)?
    /// The playing song's timed lines, the last one said, and whether to say when it has none.
    private static var lines: [(start: Double, text: String)]?
    private static var lineSaid = -1
    private static var sayNoLines = false
    private static var keptAt = -1.0
    private static var waitingForPicks = false
    private static var endSaid = ""

    private static let defaults = UserDefaults.standard

    static func start() {
        Core.listen(heard)
        // The lock screen, Control Center and a headset's buttons. The iPhone has room for either the next and the
        // previous song or skipping some seconds, not both; the place in the song can be moved there instead.
        let commands = MPRemoteCommandCenter.shared()
        func on(_ command: MPRemoteCommand, _ act: @escaping (MPRemoteCommandEvent) -> Void) {
            command.addTarget { event in
                guard playing != nil, !rating else { return .noActionableNowPlayingItem }
                act(event)
                return .success
            }
        }
        on(commands.playCommand) { _ in goOn() }
        on(commands.pauseCommand) { _ in
            player?.pause()
            keepForResume()
        }
        on(commands.togglePlayPauseCommand) { _ in _ = playOrPause() }
        on(commands.nextTrackCommand) { _ in next(atEnd: false) }
        on(commands.previousTrackCommand) { _ in previous() }
        on(commands.stopCommand) { _ in stop(said: true) }
        on(commands.changePlaybackPositionCommand) { event in
            guard let place = event as? MPChangePlaybackPositionCommandEvent else { return }
            player?.seek(to: CMTime(seconds: place.positionTime, preferredTimescale: 1000))
        }
        // However it paused or went on: here, the lock screen, a headset, a phone call.
        NotificationCenter.default.addObserver(forName: AVPlayer.rateDidChangeNotification, object: nil, queue: .main) { _ in stateChanged?() }
        // A phone call or Siri pauses the song; it goes on afterwards when the iPhone says it should.
        NotificationCenter.default.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: .main) { note in
            guard let raw = note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt, let kind = AVAudioSession.InterruptionType(rawValue: raw) else { return }
            switch kind {
            case .began:
                // The iPhone may have paused it already; it was playing if it played a moment ago.
                pausedByInterruption = pausedByInterruption || (playing != nil && Date().timeIntervalSince(lastHeardPlaying) < 0.5)
                keepForResume()
            case .ended:
                // The sleep timer may have run out during the call.
                sleepTick()
                let options = AVAudioSession.InterruptionOptions(rawValue: note.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0)
                if pausedByInterruption && options.contains(.shouldResume) && playing != nil && !rating { playNow() }
                pausedByInterruption = false
            @unknown default: break
            }
        }
    }

    private static var pausedByInterruption = false
    /// The last tick that found the song playing.
    private static var lastHeardPlaying = Date.distantPast

    private static func text(_ id: String, _ values: String...) -> String {
        var said = Core.text(id)
        for (i, value) in values.enumerated() { said = said.replacingOccurrences(of: "{\(i)}", with: value) }
        return said
    }

    private static func heard(_ event: Json) {
        switch event.str("event") {
        case "song": startPlaying(event)
        // A song moved to the trash or deleted (`gone`) stops if it's the one playing, isn't waited for, and leaves Up
        // next. One restored from the trash only leaves the trash's list.
        case "removed":
            guard event.bool("gone") else { return }
            let ids = (event["ids"] as? [String]) ?? []
            queue.removeAll { ids.contains($0.id) }
            for id in ids { _ = gaveUp(on: id) }
            if let playing, ids.contains(playing) { stop() }
        // The rows kept here, which may be in no list on screen any more, change with their song.
        case "row":
            for row in queue + [playingRow, wanted].compactMap({ $0 }) where row.id == event.str("id") { row.redraw(event.obj("change") ?? [:]) }
            // It may have a new title.
            if let row = playingRow, row.id == event.str("id") {
                let title = row.clip.str("title")
                if !title.isEmpty { playingTitle = title }
                stateChanged?()
            }
        case "autoplay": picked(event.list("rows"))
        // The page with the next song didn't come: there's nothing to stay awake for.
        case "library_failed": if wanted == nil && !waitingForPicks { letSleep() }
        case "signed_out":
            queue.removeAll()
            stop()
            forgetResume()
        // Only while lyrics are being read: one switched off before its lines came isn't armed.
        case "timed_lyrics":
            guard event.str("id") == playing, defaults.bool(forKey: "live_lyrics") else { return }
            lines = event.list("lines").map { ($0["start"] as? Double ?? 0, $0.str("text")) }
            lineSaid = -1
            if (lines ?? []).isEmpty && sayNoLines { Core.say(text("no_timed_lyrics")) }
        default: break
        }
    }

    /// Asks for a song's file; it plays when the file is in.
    static func play(_ row: Row, from list: Screen?, queued: Bool = false) {
        // Not over a song being rated.
        guard !rating else { return }
        // Resume's place goes with the song Resume asked for, and with no other.
        if resumeAt?.id != row.id { resumeAt = nil }
        guard row.canPlay else {
            resumeAt = nil
            return Core.say(Core.text("not_ready"))
        }
        wanted = row
        wantedFrom = list
        wantedQueued = queued
        pagesForNext = 0
        stayAwake()
        if let refused = Core.ask(["op": "play", "clip": row.clip]) {
            _ = gaveUp(on: row.id)
            Core.say(refused, level: "error")
        }
    }

    /// Whether this song is the one waited for, which then no longer is: fetching it failed.
    static func gaveUp(on id: String) -> Bool {
        guard wanted?.id == id else { return false }
        wanted = nil
        resumeAt = nil
        letSleep()
        return true
    }

    /// Time from the iPhone to fetch the next song with the screen off. Between two songs nothing plays, and the
    /// iPhone would stop the app before the next one is in.
    private static var awake = UIBackgroundTaskIdentifier.invalid

    private static func stayAwake() {
        guard awake == .invalid else { return }
        awake = UIApplication.shared.beginBackgroundTask(withName: "next song") { letSleep() }
    }

    private static func letSleep() {
        guard awake != .invalid else { return }
        UIApplication.shared.endBackgroundTask(awake)
        awake = .invalid
    }

    /// A list took the place of another on screen: what plays from the old one goes on from the new one.
    static func moved(_ old: Screen, _ new: Screen) {
        if from === old { from = new }
        if wantedFrom === old { wantedFrom = new }
    }

    private static func startPlaying(_ event: Json) {
        let id = event.str("id")
        // Another song was asked for meanwhile, or Stop was pressed.
        guard let row = wanted, row.id == id else { return }
        wanted = nil
        let file = URL(fileURLWithPath: event.str("path"))
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .default)
        try? AVAudioSession.sharedInstance().setActive(true)
        let startAt = resumeAt?.id == id ? resumeAt?.seconds ?? 0 : 0
        resumeAt = nil
        let made = AVPlayer(url: file)
        // At another speed the song keeps its pitch; this way of doing it is the one meant for music.
        made.currentItem?.audioTimePitchAlgorithm = .spectral
        // The sleep timer may be making it quieter.
        made.volume = player?.volume ?? 1
        if let endObserver { NotificationCenter.default.removeObserver(endObserver) }
        endObserver = NotificationCenter.default.addObserver(forName: .AVPlayerItemDidPlayToEndTime, object: made.currentItem, queue: .main) { _ in
            // Unless a song chosen meanwhile is on its way: that one is next.
            if wanted == nil { next(atEnd: true) }
        }
        if let failObserver { NotificationCenter.default.removeObserver(failObserver) }
        failObserver = NotificationCenter.default.addObserver(forName: .AVPlayerItemFailedToPlayToEndTime, object: made.currentItem, queue: .main) { _ in didntPlay() }
        player?.pause()
        player = made
        if startAt > 0 { made.seek(to: CMTime(seconds: startAt, preferredTimescale: 1000)) }
        playNow()
        letSleep()
        playingTitle = event.str("title")
        playingRow = row
        playing = id
        playingFile = file
        if !wantedQueued {
            from = wantedFrom
            fromAt = id
        }
        keepNewestFiles(file)
        lines = nil
        sayNoLines = false
        if defaults.bool(forKey: "live_lyrics") { askForLines(row) }
        // The song is kept for Resume once; afterwards only where it is.
        defaults.set(jsonText(row.json), forKey: "resume_row")
        defaults.set(startAt, forKey: "resume_seconds")
        keptAt = startAt
        MPNowPlayingInfoCenter.default().nowPlayingInfo = [MPMediaItemPropertyTitle: event.str("title"), MPMediaItemPropertyArtist: event.str("artist")]
        showCover(event.str("image"), for: id)
        startTicking()
        fetchAhead()
    }

    /// The song's cover picture on the lock screen and in Control Center, once it's fetched, if the song still plays.
    private static func showCover(_ address: String, for id: String) {
        guard let url = URL(string: address), url.scheme == "https" else { return }
        URLSession.shared.dataTask(with: url) { data, _, _ in
            guard let data, let picture = UIImage(data: data) else { return }
            DispatchQueue.main.async {
                guard playing == id, var shown = MPNowPlayingInfoCenter.default().nowPlayingInfo else { return }
                shown[MPMediaItemPropertyArtwork] = MPMediaItemArtwork(boundsSize: picture.size) { _ in picture }
                MPNowPlayingInfoCenter.default().nowPlayingInfo = shown
            }
        }.resume()
    }

    /// Where the song is, and how long it is, for the lock screen's place in the song.
    private static func showPlace() {
        guard var shown = MPNowPlayingInfoCenter.default().nowPlayingInfo else { return }
        shown[MPNowPlayingInfoPropertyElapsedPlaybackTime] = position
        shown[MPMediaItemPropertyPlaybackDuration] = length
        shown[MPNowPlayingInfoPropertyPlaybackRate] = Double(player?.rate ?? 0)
        MPNowPlayingInfoCenter.default().nowPlayingInfo = shown
    }

    /// The song after the playing one is fetched now, so it starts at once when its turn comes.
    private static func fetchAhead() {
        guard playing != nil, let next = following() else { return }
        Core.send(["op": "fetch_ahead", "clip": next.clip])
    }

    private static func following() -> Row? { queue.first(where: { $0.canPlay }) ?? afterInList() }

    /// Nil when the last song played from the list has left it (the list was read again).
    private static func afterInList() -> Row? {
        guard let rows = from?.rows, let at = rows.firstIndex(where: { $0.id == fromAt }) else { return nil }
        return rows[(at + 1)...].first { $0.isSong && $0.canPlay }
    }

    /// The next song: Up next's first, or the one after in the list it's playing from, fetching the list's next
    /// page when it has one. `atEnd`: the song ended by itself, so the end of the list is said.
    static func next(atEnd: Bool) {
        guard playing != nil else {
            if !atEnd { Core.say(Core.text("nothing_playing")) }
            return
        }
        if atEnd && sleepAtSongEnd {
            sleepAtSongEnd = false
            stop()
            return Core.remember(text("sleep_stopped"))
        }
        if let queued = queue.first(where: { $0.canPlay }) {
            queue.removeAll { $0.id == queued.id }
            return play(queued, from: from, queued: true)
        }
        guard let list = from else { return ended(atEnd, Core.text("end_of_list")) }
        let was = playing
        // Once the page is in, unless another song was chosen meanwhile.
        let pageIn: () -> Void = {
            guard playing == was && wanted == nil else { return }
            pagesForNext += 1
            next(atEnd: atEnd)
        }
        if let next = afterInList() {
            play(next, from: list)
        } else if pagesForNext < mostPagesForNext, list.more?(pageIn) == true {
            stayAwake()
        } else {
            ended(atEnd, list.end ?? Core.text("end_of_list"))
        }
    }

    /// The list has no song after this one. When the song ended by itself and Settings allows it, songs Suno
    /// picks keep playing, as on the desktop; otherwise the end is said, quietly when it came by itself.
    private static func ended(_ atEnd: Bool, _ said: String) {
        pagesForNext = 0
        if atEnd, let seed = playing, !waitingForPicks, defaults.bool(forKey: "autoplay") {
            endSaid = said
            // Refused (signed out): the end is said, and the next end asks again.
            waitingForPicks = Core.ask(["op": "autoplay", "seed": seed]) == nil
            if waitingForPicks { return stayAwake() }
        }
        // Next pressed while Suno's picks were on their way: they aren't wanted any more.
        waitingForPicks = false
        if atEnd { nothingPlays() }
        Core.say(said, level: atEnd ? "quiet" : "")
    }

    /// Nothing plays any more: the lock screen no longer shows a song, and other apps may play again.
    private static func nothingPlays() {
        playing = nil
        playingRow = nil
        playingFile = nil
        lines = nil
        failures = 0
        timer?.invalidate()
        player?.pause()
        player = nil
        MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        letSleep()
    }

    /// The song's file won't play: it isn't kept to fail again, that's said, and the next song plays, as at a song's
    /// end. After a few in a row nothing more is tried, rather than fetching a whole list that won't play.
    private static func didntPlay() {
        // Once for each song: the player says so, and the timer finds it too.
        guard playing != nil, let file = playingFile else { return }
        playingFile = nil
        Core.log("playing didn't work: \(player?.currentItem?.error?.localizedDescription ?? "no reason given")")
        try? FileManager.default.removeItem(at: file)
        failures += 1
        Core.say(Core.text("didnt_play"), level: "error")
        if failures >= failuresInARow { stop() } else if wanted == nil { next(atEnd: true) }
    }

    private static func picked(_ rows: [Json]) {
        guard waitingForPicks else { return }
        waitingForPicks = false
        // Something else started meanwhile: the picks aren't wanted any more.
        if wanted != nil || isPlaying { return }
        if rows.isEmpty {
            nothingPlays()
            return Core.say(endSaid, level: "quiet")
        }
        queue.append(contentsOf: rows.map(Row.init))
        next(atEnd: true)
    }

    static func previous() {
        guard playing != nil, let list = from else {
            if playing == nil { Core.say(Core.text("nothing_playing")) } else { player?.seek(to: .zero) }
            return
        }
        let at = list.rows.firstIndex { $0.id == fromAt } ?? 0
        if let before = list.rows[..<at].last(where: { $0.isSong && $0.canPlay }) {
            play(before, from: list)
        } else {
            player?.seek(to: .zero)
            Core.say(text("first_song"))
        }
    }

    private static var isPlaying: Bool { (player?.rate ?? 0) > 0 }
    private static var position: Double { player?.currentTime().seconds.nanToZero ?? 0 }
    private static var length: Double { player?.currentItem?.duration.seconds.nanToZero ?? 0 }

    static func seekBy(_ seconds: Double) {
        guard playing != nil, let player else { return Core.say(Core.text("nothing_playing")) }
        player.seek(to: CMTime(seconds: max(position + seconds, 0), preferredTimescale: 1000))
    }

    /// Back or forward a part of the song, in percent of its length.
    static func seekPercent(_ percent: Int) {
        guard length > 0 else { return Core.say(Core.text("nothing_playing")) }
        seekBy(length * Double(percent) / 100)
    }

    static func restart() {
        guard playing != nil else { return Core.say(Core.text("nothing_playing")) }
        player?.seek(to: .zero)
    }

    /// Pauses or goes on, saying which. False when nothing is playing.
    static func playOrPause() -> Bool {
        guard playing != nil, let player else { return false }
        if isPlaying {
            player.pause()
            keepForResume()
            Core.say(Core.text("paused"))
        } else if goOn() {
            Core.say(Core.text("playing"))
        }
        return true
    }

    /// Plays on from where the song is. False when its file didn't play and was deleted: it's fetched again, and
    /// said when it starts.
    @discardableResult
    private static func goOn() -> Bool {
        if wanted == nil {
            if playingFile == nil, let row = playingRow {
                play(row, from: from, queued: row.id != fromAt)
                return false
            }
            // At its end with nothing after it on the way (the list's next page didn't load): from the start again.
            if length > 0 && position >= length - 0.5 { player?.seek(to: .zero) }
        }
        playNow()
        return true
    }

    /// Plays at the speed chosen: the player's own `play` is always at the normal one.
    private static func playNow() { player?.rate = Float(speed) / 100 }

    /// The cue that VoiceOver reached the playing song: the desktop's soft 30 ms tick, made here, over the song.
    private static let tick: AVAudioPlayer? = {
        let rate = 44_100
        let count = rate * 30 / 1000
        var samples = Data(capacity: count * 2)
        for i in 0..<count {
            let t = Double(i) / Double(rate)
            let value = Int16(sin(2 * .pi * 1800 * t) * exp(-t * 180) * 0.3 * Double(Int16.max))
            withUnsafeBytes(of: value.littleEndian) { samples.append(contentsOf: $0) }
        }
        // A WAV file around the samples, so the system's player takes it.
        var wav = Data()
        func put<T: FixedWidthInteger>(_ value: T) { withUnsafeBytes(of: value.littleEndian) { wav.append(contentsOf: $0) } }
        wav.append(contentsOf: Array("RIFF".utf8)); put(UInt32(36 + samples.count))
        wav.append(contentsOf: Array("WAVEfmt ".utf8)); put(UInt32(16)); put(UInt16(1)); put(UInt16(1))
        put(UInt32(rate)); put(UInt32(rate * 2)); put(UInt16(2)); put(UInt16(16))
        wav.append(contentsOf: Array("data".utf8)); put(UInt32(samples.count))
        wav.append(samples)
        return try? AVAudioPlayer(data: wav)
    }()

    static func click() {
        guard let tick else { return }
        tick.currentTime = 0
        tick.play()
    }

    /// Listen for Credits is open: its songs play on a player of their own. What was playing is paused, without a word,
    /// and nothing starts here, from a headset's button either, until it's closed.
    static var rating = false {
        didSet {
            if rating { pauseAndCallOff() }
        }
    }

    /// What's playing pauses, and a song on its way won't start by itself.
    private static func pauseAndCallOff() {
        wanted = nil
        resumeAt = nil
        waitingForPicks = false
        pausedByInterruption = false
        letSleep()
        player?.pause()
        keepForResume()
    }

    static func stop(said: Bool = false) {
        wanted = nil
        waitingForPicks = false
        resumeAt = nil
        from = nil
        fromAt = nil
        // The song the sleep timer waited for has no end now.
        sleepAtSongEnd = false
        nothingPlays()
        if said { Core.say(Core.text("stopped")) }
    }

    /// The song playing or paused, by its title, and whether it's playing now; nil for none.
    static var state: (title: String, playing: Bool)? { playing == nil ? nil : (title: playingTitle, playing: isPlaying) }

    /// What's playing: the song and where it is, as the desktop's F3 says it.
    static func nowPlaying() {
        guard playing != nil, player != nil else { return Core.say(Core.text("nothing_playing")) }
        let at = time(position)
        let place = length > 0 ? text("of", at, time(length)) : at
        let placeAndSpeed = speed == normalSpeed ? place : text("at_speed", place, String(speed))
        Core.say(text(isPlaying ? "playing_at" : "paused_at", playingTitle, placeAndSpeed))
    }

    // ── Speed and the sleep timer ───────────────────────────────────────

    private static let normalSpeed = 100
    /// How fast songs play, in percent. It lasts until Tin Pan closes, as on the desktop.
    private static var speed = normalSpeed

    static func askForSpeeds() -> Json { ["op": "speeds", "now": speed] }

    static func playAt(_ percent: Int, said: String) {
        speed = percent
        if isPlaying { playNow() }
        sayOnceClosed(said)
    }

    /// Says what was chosen after its list has closed: VoiceOver reading the list under it would cut it off.
    private static func sayOnceClosed(_ said: String) {
        DispatchQueue.main.async { Core.say(said) }
    }

    /// When the sleep timer pauses the song, or that it waits for the song's end.
    private static var sleepAt: Date?
    private static var sleepAtSongEnd = false
    private static var sleepTimer: Timer?
    /// The sleep timer's song gets quieter over its last seconds.
    private static let sleepFade = 10.0
    /// Tin Pan was asleep past the sleep timer's end by more than this, so nothing was playing then.
    private static let sleptThrough = 5.0

    static func askForSleepTimes() -> Json {
        var request: Json = ["op": "sleep_times", "song_end": sleepAtSongEnd]
        if let left = sleepAt?.timeIntervalSinceNow, left > 0 { request["left"] = Int(left.rounded(.up)) }
        return request
    }

    /// The sleep timer: in this many seconds, at the end of the song playing, or neither for off.
    static func sleep(seconds: Int, atSongEnd: Bool, said: String) {
        sleepTimer?.invalidate()
        sleepTimer = nil
        player?.volume = 1
        sleepAtSongEnd = atSongEnd
        sleepAt = seconds > 0 ? Date().addingTimeInterval(Double(seconds)) : nil
        if seconds > 0 {
            let ticking = Timer(timeInterval: 0.25, repeats: true) { _ in sleepTick() }
            RunLoop.main.add(ticking, forMode: .common)
            sleepTimer = ticking
        }
        sayOnceClosed(said)
    }

    /// The song gets quieter over the sleep timer's last seconds, then pauses. Nothing is said, so as not to wake
    /// anyone; the messages have it.
    private static func sleepTick() {
        guard let left = sleepAt?.timeIntervalSinceNow else { return }
        if left > 0 {
            player?.volume = Float(min(left / sleepFade, 1))
            return
        }
        sleepTimer?.invalidate()
        sleepTimer = nil
        sleepAt = nil
        // One a phone call paused would go on by itself afterwards, however long the call.
        if pausedByInterruption || (left > -sleptThrough && (wanted != nil || waitingForPicks || isPlaying)) {
            pauseAndCallOff()
            Core.remember(text("sleep_paused"))
        }
        player?.volume = 1
    }

    private static func time(_ seconds: Double) -> String {
        let total = Int(seconds)
        let (h, m, s) = (total / 3600, total / 60 % 60, total % 60)
        return h > 0 ? String(format: "%d:%02d:%02d", h, m, s) : String(format: "%d:%02d", m, s)
    }

    // ── Up next ─────────────────────────────────────────────────────────

    private static func title(_ row: Row) -> String {
        let named = (row.clip["title"] as? String) ?? ""
        return named.trimmingCharacters(in: .whitespaces).isEmpty ? row.text : named
    }

    /// Add to queue (last) or Play next (first).
    static func enqueue(_ row: Row, first: Bool) {
        guard row.canPlay else { return Core.say(text("cant_play_yet", title(row))) }
        queue.removeAll { $0.id == row.id }
        if first { queue.insert(row, at: 0) } else { queue.append(row) }
        Core.say(first ? text("plays_next", title(row)) : text("added_to_queue", title(row)))
        fetchAhead()
    }

    static func queued() -> [Row] { queue }

    static func unqueue(_ row: Row) {
        queue.removeAll { $0.id == row.id }
        Core.say(text("removed_from_queue", title(row)))
        fetchAhead()
    }

    static func clearQueue() {
        guard !queue.isEmpty else { return Core.say(text("queue_empty")) }
        queue.removeAll()
        Core.say(text("queue_cleared"))
        fetchAhead()
    }

    /// A song picked in the Up next list plays from there, and leaves it.
    static func playQueued(_ row: Row) {
        queue.removeAll { $0.id == row.id }
        play(row, from: from, queued: true)
    }

    // ── Resume ──────────────────────────────────────────────────────────

    /// The last song played, from where it was.
    static func resume() {
        guard let saved = defaults.string(forKey: "resume_row"), let json = parseJson(saved) as? Json else { return Core.say(text("nothing_to_resume")) }
        let row = Row(json)
        let seconds = defaults.double(forKey: "resume_seconds")
        resumeAt = (row.id, seconds)
        Core.say(text("resuming", title(row), time(seconds)))
        play(row, from: nil)
    }

    /// Where the song is, for Resume; written only when it has moved, as the desktop does.
    private static func keepForResume() {
        guard playingRow != nil else { return }
        let seconds = position.rounded(.down)
        let at = length > 0 && length - seconds < startOverWithin ? 0 : seconds
        guard at != keptAt else { return }
        keptAt = at
        defaults.set(at, forKey: "resume_seconds")
    }

    private static func forgetResume() {
        defaults.removeObject(forKey: "resume_row")
        defaults.removeObject(forKey: "resume_seconds")
    }

    // ── Lyrics as they're sung ──────────────────────────────────────────

    static func toggleLiveLyrics() {
        let on = !defaults.bool(forKey: "live_lyrics")
        defaults.set(on, forKey: "live_lyrics")
        Core.say(text(on ? "lyrics_on" : "lyrics_off"))
        lines = nil
        if on, let row = playingRow {
            sayNoLines = true
            askForLines(row)
        }
    }

    static func toggleAllLines() {
        let on = !defaults.bool(forKey: "all_lyric_lines")
        defaults.set(on, forKey: "all_lyric_lines")
        Core.say(text(on ? "all_lines_on" : "all_lines_off"))
        if defaults.bool(forKey: "live_lyrics"), let row = playingRow { askForLines(row) }
    }

    private static func askForLines(_ row: Row) {
        Core.send(["op": "timed_lyrics", "clip": row.clip, "all_lines": defaults.bool(forKey: "all_lyric_lines")])
    }

    /// Every tenth of a second while playing: the line being sung, said once it starts; and now and then, where
    /// the song is, for Resume.
    private static func startTicking() {
        timer?.invalidate()
        var lastKept = Date()
        var lastShown = Date.distantPast
        let ticking = Timer(timeInterval: 0.1, repeats: true) { _ in
            guard playing != nil else { return }
            if player?.currentItem?.status == .failed { return didntPlay() }
            // The lock screen's place in the song, once a second, paused or not.
            if Date().timeIntervalSince(lastShown) >= 1 {
                lastShown = Date()
                showPlace()
            }
            guard isPlaying else { return }
            lastHeardPlaying = Date()
            if player?.currentItem?.status == .readyToPlay { failures = 0 }
            if let all = lines {
                let at = position + lyricsLead
                let index = all.lastIndex { $0.start <= at } ?? -1
                if index != lineSaid {
                    lineSaid = index
                    if index >= 0, !all[index].text.trimmingCharacters(in: .whitespaces).isEmpty { Core.sayNow(all[index].text) }
                }
            }
            if Date().timeIntervalSince(lastKept) >= 5 {
                lastKept = Date()
                keepForResume()
            }
        }
        // In the common mode, so lines are still said while a list is being scrolled.
        RunLoop.main.add(ticking, forMode: .common)
        timer = ticking
    }

    /// Song files are kept for playing again; only the newest few stay.
    private static func keepNewestFiles(_ current: URL) {
        try? FileManager.default.setAttributes([.modificationDate: Date()], ofItemAtPath: current.path)
        let all = (try? FileManager.default.contentsOfDirectory(at: Core.songDir, includingPropertiesForKeys: [.contentModificationDateKey])) ?? []
        // The songs being rated have a folder of their own, which isn't one of these.
        let newestFirst = all.filter { !$0.hasDirectoryPath }.sorted {
            let a = (try? $0.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast
            let b = (try? $1.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast
            return a > b
        }
        for old in newestFirst.dropFirst(songFilesKept) { try? FileManager.default.removeItem(at: old) }
    }
}

extension Double {
    var nanToZero: Double { isNaN || isInfinite ? 0 : self }
}
