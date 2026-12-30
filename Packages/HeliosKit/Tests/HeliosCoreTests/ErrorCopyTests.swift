import Testing
@testable import HeliosCore

struct ErrorCopyTests {
    /// Every message must read well with a name in it and without one.
    @Test(arguments: ErrorCode.allCases, ["Mail", nil])
    func everyCodeHasAMessage(code: ErrorCode, subject: String?) {
        let message = ErrorCopy.message(HeliosError(code, subject: subject))
        #expect(message.hasSuffix(".") && message.count > 5, "\(message)")
        #expect(message.first?.isUppercase == true || message.hasPrefix("macOS"), "\(message)")
        for leftover in ["{", "nil", "Optional", "  ", "..", " ."] { #expect(!message.contains(leftover), "\(message)") }
        #expect(!message.lowercased().contains("error"), "says what happened instead: \(message)")
        if let button = ErrorCopy.button(HeliosError(code, subject: subject)) { #expect(!button.title.isEmpty && !button.title.hasSuffix(".")) }
    }

    @Test func subjectIsFilledIn() {
        #expect(ErrorCopy.message(HeliosError(.controlNotAllowed, subject: "Mail")) == "Helios is not allowed to use Mail yet.")
        #expect(ErrorCopy.button(HeliosError(.controlNotAllowed, subject: "Mail")) == ErrorButton(title: "Allow Mail…", action: .allowApp))
        #expect(ErrorCopy.message(HeliosError(.notEnoughDisk, subject: "12 GB")) == "Not enough disk space. 12 GB more is needed.")
        #expect(ErrorCopy.message(HeliosError(.engineCrashed, subject: "Qwen3.5-9B")) == "Qwen3.5-9B stopped working three times in a row.")
    }

    @Test func detailIsNeverShown() {
        #expect(!ErrorCopy.message(HeliosError(.engineRefused, detail: "HTTP 400 secret")).contains("secret"))
    }

    @Test func whatNeedsNoStepHasNoButton() {
        #expect(ErrorCopy.button(HeliosError(.stopped)) == nil)
        #expect(ErrorCopy.button(HeliosError(.userDeclined)) == nil)
        #expect(ErrorCopy.button(HeliosError(.downloadFailed))?.action == .resumeDownload)
    }
}
