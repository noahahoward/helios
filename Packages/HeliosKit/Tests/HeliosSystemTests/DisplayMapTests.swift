import CoreGraphics
import HeliosCore
import Testing
@testable import HeliosSystem

struct DisplayMapTests {
    private let main = DisplayInfo(id: 1, bounds: GlobalRect(x: 0, y: 0, width: 1728, height: 1117), scale: 2, name: "Built-in", isMain: true)
    private let left = DisplayInfo(id: 2, bounds: GlobalRect(x: -1920, y: 37, width: 1920, height: 1080), scale: 1, name: "Left", isMain: false)
    private let above = DisplayInfo(id: 3, bounds: GlobalRect(x: 200, y: -900, width: 1440, height: 900), scale: 2, name: "Above", isMain: false)
    private var map: DisplayMap { DisplayMap(displays: [main, left, above], mainHeight: 1117) }

    @Test func appKitCountsFromTheBottom() {
        #expect(map.global(CocoaRect(CGRect(x: 0, y: 0, width: 100, height: 50))) == GlobalRect(x: 0, y: 1067, width: 100, height: 50))
        #expect(map.global(CocoaRect(CGRect(x: 200, y: 1117, width: 1440, height: 900))) == above.bounds, "a display above has negative y")
        #expect(map.cocoa(GlobalRect(x: 0, y: 0, width: 10, height: 10)) == CocoaRect(CGRect(x: 0, y: 1107, width: 10, height: 10)))
    }

    @Test func findsTheDisplayOfAPoint() {
        #expect(map.display(containing: GlobalPoint(x: -10, y: 500)) == left)
        #expect(map.display(containing: GlobalPoint(x: 300, y: -1)) == above)
        #expect(map.display(containing: GlobalPoint(x: 0, y: 0)) == main)
        #expect(map.display(containing: GlobalPoint(x: -10, y: 10)) == nil, "above the left display there is nothing")
    }

    @Test func aWindowBelongsToTheDisplayWithMostOfIt() {
        #expect(map.display(mostlyContaining: GlobalRect(x: -300, y: 100, width: 500, height: 100)) == left)
        #expect(map.display(mostlyContaining: GlobalRect(x: -200, y: 100, width: 500, height: 100)) == main)
        #expect(map.display(mostlyContaining: GlobalRect(x: 9000, y: 0, width: 10, height: 10)) == nil)
    }

    @Test func aPlaceOnADisplayCountsFromItsOwnCorner() {
        #expect(map.local(GlobalRect(x: -1820, y: 137, width: 800, height: 600), on: left) == CGRect(x: 100, y: 100, width: 800, height: 600))
    }

    @Test func nothingIsLostOnTheWayThereAndBack() {
        var random = SystemRandomNumberGenerator()
        for _ in 0..<200 {
            let r = GlobalRect(x: Double(Int.random(in: -4000...4000, using: &random)), y: Double(Int.random(in: -4000...4000, using: &random)),
                               width: Double(Int.random(in: 1...3000, using: &random)), height: Double(Int.random(in: 1...3000, using: &random)))
            #expect(map.global(map.cocoa(r)) == r)
        }
    }

    @Test func pointsInAPictureRunFrom0To1000() {
        let seen = GlobalRect(x: -100, y: 50, width: 800, height: 400)
        #expect(DisplayMap.point(NormalizedPoint(x: 0, y: 0), in: seen) == GlobalPoint(x: -100, y: 50))
        #expect(DisplayMap.point(NormalizedPoint(x: 500, y: 500), in: seen) == GlobalPoint(x: 300, y: 250))
        // The far corner has to stay inside: one point further belongs to whatever is next to it.
        let corner = DisplayMap.point(NormalizedPoint(x: 1000, y: 1000), in: seen)
        #expect(seen.contains(corner) && corner.x > 698 && corner.y > 448)
        for wild in [NormalizedPoint(x: -50, y: 500), NormalizedPoint(x: 500, y: 99_999), NormalizedPoint(x: .min, y: .max)] {
            #expect(seen.contains(DisplayMap.point(wild, in: seen)), "whatever a model writes, the point stays in the picture it saw")
        }
        #expect(DisplayMap.normalized(GlobalPoint(x: 300, y: 250), in: seen) == NormalizedPoint(x: 500, y: 500))
        #expect(DisplayMap.normalized(GlobalPoint(x: 701, y: 250), in: seen) == nil)
    }
}
