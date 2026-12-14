import Foundation

enum PhraseSearch {
    private static let searchLocale = Locale(identifier: "en_US_POSIX")

    private struct Term {
        let text: String
        let ascii: [UInt8]?

        init(_ text: String) {
            self.text = text
            ascii = text.utf8.allSatisfy { $0 < 128 } ? Array(text.utf8) : nil
        }
    }

    static func filter(_ phrases: [SavedPhrase], query: String) -> [SavedPhrase] {
        let terms = query.split(whereSeparator: \.isWhitespace).map { normalize(String($0)) }.filter { !$0.isEmpty }
        guard !terms.isEmpty else { return phrases }
        let searchTerms = terms.map(Term.init)
        let asciiQuery = searchTerms.allSatisfy { $0.ascii != nil }

        return phrases.filter { phrase in
            var unmatched = searchTerms
            // Try both titles first so a title hit can skip processing long bodies.
            for field in [phrase.title, phrase.englishTitle, phrase.text, phrase.englishText] where !field.isEmpty {
                if asciiQuery, removeASCIIMatches(from: &unmatched, in: field) {
                    if unmatched.isEmpty { return true }
                    continue
                }
                let normalized = normalize(field)
                unmatched.removeAll { matches($0.text, in: normalized) }
                if unmatched.isEmpty { return true }
            }
            return false
        }
    }

    private static func removeASCIIMatches(from terms: inout [Term], in field: String) -> Bool {
        field.utf8.withContiguousStorageIfAvailable { bytes in
            guard bytes.allSatisfy({ $0 < 128 }) else { return false }
            // Normalized ASCII terms contain no punctuation or whitespace,
            // so the subsequence scan already ignores those bytes in the field.
            terms.removeAll { term in
                guard let target = term.ascii else { return false }
                var next = 0
                for byte in bytes {
                    let folded = (65...90).contains(byte) ? byte + 32 : byte
                    if folded == target[next] {
                        next += 1
                        if next == target.count { return true }
                    }
                }
                return false
            }
            return true
        } ?? false
    }

    private static func normalize(_ value: String) -> String {
        value.folding(options: [.caseInsensitive, .diacriticInsensitive, .widthInsensitive], locale: searchLocale)
            .filter { !$0.isWhitespace && !$0.isPunctuation }
    }

    private static func matches(_ term: String, in text: String) -> Bool {
        var remaining = term[...]
        for character in text {
            if character == remaining.first { remaining.removeFirst() }
            if remaining.isEmpty { return true }
        }
        return false
    }
}
