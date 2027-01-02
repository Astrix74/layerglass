// Groups sessions by most recent activity. Group titles and times in rows use the same calendar.
import Foundation

/// Sessions from the same day or time period.
struct SessionDay {
    let title: String
    let rows: [SessionSummary]

    /// Arranges headings and sessions in one column. Row IDs exclude the date so a session stays the same row when it
    /// moves to another day.
    enum Line: Identifiable {
        case day(String, sessions: [String], first: Bool)
        case session(SessionSummary, first: Bool, last: Bool)

        var id: String {
            switch self {
            case .day(let title, _, _): "day:\(title)"
            case .session(let row, _, _): row.id
            }
        }
    }

    /// The rows after grouping by date.
    static func lines(_ rows: [SessionSummary]) -> [Line] {
        group(rows).enumerated().flatMap { number, day in
            [.day(day.title, sessions: day.rows.map(\.id), first: number == 0)]
                + day.rows.indices.map { .session(day.rows[$0], first: $0 == 0, last: $0 == day.rows.count - 1) }
        }
    }

    /// Groups the time-sorted `rows` into Today, Yesterday, Previous 7 Days, Previous 30 Days, and earlier months. Each
    /// group appears only once.
    static func group(_ rows: [SessionSummary], now: Date = .now, calendar: Calendar = .current) -> [SessionDay] {
        var days: [(title: String, rows: [SessionSummary])] = []
        for row in rows {
            let title = title(of: row.lastActive.map(Date.init(milliseconds:)), now: now, calendar: calendar)
            if let at = days.lastIndex(where: { $0.title == title }) { days[at].rows.append(row) } else { days.append((title, [row])) }
        }
        return days.map { SessionDay(title: $0.title, rows: $0.rows) }
    }

    /// Shows only the time for today and yesterday because the group title supplies the date. Other dates include
    /// records left in the future when the clock moves back.
    static func time(_ date: Date, now: Date = .now, calendar: Calendar = .current) -> String {
        let today = calendar.startOfDay(for: now)
        let yesterday = calendar.date(byAdding: .day, value: -1, to: today) ?? today
        let recent = date >= yesterday && (date < today || calendar.isDate(date, inSameDayAs: today))
        let style = Date.FormatStyle(calendar: calendar, timeZone: calendar.timeZone)
        return date.formatted(recent ? style.hour().minute() : style.month().day())
    }

    /// The group a timestamp belongs to.
    private static func title(of date: Date?, now: Date, calendar: Calendar) -> String {
        guard let date else { return String(localized: "Unknown time") }
        let days = calendar.dateComponents([.day], from: calendar.startOfDay(for: date), to: calendar.startOfDay(for: now)).day ?? 0
        return switch days {
        case ..<0: date.formatted(Date.FormatStyle(calendar: calendar, timeZone: calendar.timeZone).year().month().day())
        case 0: String(localized: "Today")
        case 1: String(localized: "Yesterday")
        case 2...7: String(localized: "Previous 7 Days")
        case 8...30: String(localized: "Previous 30 Days")
        default: date.formatted(Date.FormatStyle(calendar: calendar, timeZone: calendar.timeZone).year().month(.wide))
        }
    }
}
