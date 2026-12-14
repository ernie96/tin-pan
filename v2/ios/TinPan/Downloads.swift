import Foundation

/// A finished download: its files go to the app's Documents folder, under "Tin Pan", which the Files app shows
/// in On My iPhone, Tin Pan. The folder Tin Pan's own code wrote them in is emptied.
enum Downloads {
    static var folder: URL {
        let url = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0].appendingPathComponent("Tin Pan", isDirectory: true)
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    /// True when every file was kept.
    static func keep(_ event: Json) -> Bool {
        let files = event.list("files")
        // A download with no files didn't work, as on Android.
        var allKept = !files.isEmpty
        for file in files {
            let from = URL(fileURLWithPath: file.str("path"))
            // A plain name only: what's kept stays in the folder.
            let name = (file.str("name") as NSString).lastPathComponent
            let to = folder.appendingPathComponent(name.isEmpty ? from.lastPathComponent : name)
            do {
                if FileManager.default.fileExists(atPath: to.path) { try FileManager.default.removeItem(at: to) }
                try FileManager.default.moveItem(at: from, to: to)
            } catch {
                NSLog("TinPan: a download wasn't kept: \(error)")
                allKept = false
            }
        }
        // Emptied only when everything left it: a file that couldn't be moved isn't thrown away.
        let dir = event.str("dir")
        if allKept && !dir.isEmpty { try? FileManager.default.removeItem(atPath: dir) }
        return allKept
    }
}
