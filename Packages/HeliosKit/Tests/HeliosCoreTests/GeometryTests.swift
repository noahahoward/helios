import Foundation
import Testing
@testable import HeliosCore

struct GeometryTests {
    @Test func rectangleKnowsItsCenterAndWhatIsInside() {
        let rect = GlobalRect(x: -10, y: 20, width: 40, height: 10)
        #expect(rect.center == GlobalPoint(x: 10, y: 25))
        #expect(rect.contains(GlobalPoint(x: -10, y: 20)) && rect.contains(GlobalPoint(x: 29.9, y: 29.9)))
        #expect(!rect.contains(GlobalPoint(x: 30, y: 25)) && !rect.contains(GlobalPoint(x: 0, y: 30)), "the far edges belong to the neighbour")
    }

    @Test func overlapOfTwoRectangles() {
        let a = GlobalRect(x: 0, y: 0, width: 10, height: 10)
        #expect(a.overlap(with: GlobalRect(x: 5, y: 6, width: 10, height: 10)) == GlobalRect(x: 5, y: 6, width: 5, height: 4))
        #expect(a.overlap(with: GlobalRect(x: 10, y: 0, width: 5, height: 5)) == nil, "touching is not overlapping")
    }

    /// Titles may change while a window stays the same, numbers do not.
    @Test func windowIsKnownByNumberElseByTitle() {
        let frame = GlobalRect(x: 0, y: 0, width: 1, height: 1)
        #expect(WindowRef(number: 7, title: "a", frame: frame, isDialog: false).key == WindowRef(number: 7, title: "b", frame: frame, isDialog: false).key)
        #expect(WindowRef(number: nil, title: "a", frame: frame, isDialog: false).key != WindowRef(number: nil, title: "b", frame: frame, isDialog: false).key)
        #expect(WindowRef(number: nil, title: "7", frame: frame, isDialog: false).key != WindowRef(number: 7, title: "", frame: frame, isDialog: false).key)
    }
}
