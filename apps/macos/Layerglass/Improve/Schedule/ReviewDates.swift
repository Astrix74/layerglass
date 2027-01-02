// Automatic reviews follow the local calendar. Catch-up checks compare only the most recent scheduled time without
// accumulating elapsed seconds.
import Foundation

/// The most recent due time and the time of the next check.
struct ReviewDates: Equatable {
    let due: Date?
    let next: Date

    /// The backend numbers Monday as 1 and the system numbers Sunday as 1. Advances by calendar days to keep the same
    /// local hour across daylight saving changes.
    init(schedule: Schedule, last: Date, now: Date, calendar: Calendar) {
        let today = calendar.startOfDay(for: now)
        let weekday = (calendar.component(.weekday, from: today) + 5) % 7 + 1
        let offset = schedule.weekday.map { (weekday - Int($0) + 7) % 7 } ?? 0
        let period = schedule.weekday == nil ? 1 : 7

        /// Moves a missing spring hour forward to the next valid time and uses the first occurrence of a repeated fall
        /// hour.
        func occurrence(_ days: Int) -> Date {
            let day = calendar.date(byAdding: .day, value: days, to: today) ?? today
            let hour = Int(schedule.hour)
            if let time = calendar.date(
                bySettingHour: hour, minute: 0, second: 0, of: day,
                matchingPolicy: .nextTime, repeatedTimePolicy: .first, direction: .forward
            ), calendar.isDate(time, inSameDayAs: day) {
                return time
            }
            // Some regions skip only half an hour. The system can schedule a missing hour on the following day.
            var next = calendar.startOfDay(for: day)
            while calendar.component(.hour, from: next) < hour,
                let minute = calendar.date(byAdding: .minute, value: 1, to: next), calendar.isDate(minute, inSameDayAs: day)
            {
                next = minute
            }
            return next
        }

        let current = occurrence(-offset)
        let latest = current <= now ? current : occurrence(-offset - period)
        due = latest > min(last, now) ? latest : nil
        next = current > now ? current : occurrence(period - offset)
    }
}
