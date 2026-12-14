import XCTest

/// Starts Tin Pan in the simulator, signed out (a fresh simulator has no saved sign-in), and checks what VoiceOver
/// finds: the line Tin Pan said, the Sign in button and the More options menu. Starting at all means Tin Pan's own
/// code loaded and answered.
final class LaunchTests: XCTestCase {
    func testStartsSignedOutWithItsControlsNamed() {
        let app = XCUIApplication()
        app.launch()
        XCTAssertTrue(app.buttons["Sign in"].waitForExistence(timeout: 30), "the Sign in button")
        XCTAssertTrue(app.buttons["More options"].exists, "the More options menu")
        let said = app.staticTexts.containing(NSPredicate(format: "label CONTAINS[c] %@", "signed in")).firstMatch
        XCTAssertTrue(said.waitForExistence(timeout: 10), "what Tin Pan said at start")
    }

    func testMoreOptionsOffersSigningIn() {
        let app = XCUIApplication()
        app.launch()
        // The message about Tin Pan, when there is one, covers the main screen first, as on the desktop.
        let close = app.buttons["Close"]
        if close.waitForExistence(timeout: 30) { close.tap() }
        let more = app.buttons["More options"]
        XCTAssertTrue(more.waitForExistence(timeout: 30), "the More options menu")
        let free = expectation(for: NSPredicate(format: "isHittable == true"), evaluatedWith: more)
        if XCTWaiter.wait(for: [free], timeout: 15) != .completed {
            // What's on screen instead, for the log.
            print(app.debugDescription)
            XCTFail("More options can't be pressed")
            return
        }
        more.tap()
        XCTAssertTrue(app.buttons["Sign in"].waitForExistence(timeout: 10), "Sign in in the menu")
    }
}
