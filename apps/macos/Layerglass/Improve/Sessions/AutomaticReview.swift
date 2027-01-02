// The automatic review switch and run time for the current scope. When automatic reviews are enabled for this Mac as a
// whole, projects show only the effective schedule.
import SwiftUI

/// Lets users choose the frequency first and then a time in whole hours. Monday through Sunday correspond to 1 through
/// 7 in the backend.
struct AutomaticReview: View {
    @Environment(ImproveModel.self) private var model

    var body: some View {
        let reviews = model.reviews
        let covered = reviews.state?.covered
        let schedule = covered ?? reviews.state?.schedule
        VStack(alignment: .trailing, spacing: Layout.tightSpacing) {
            HStack(spacing: Layout.headerGap) {
                if let schedule {
                    timeMenu(schedule)
                }
                Toggle(
                    "Automatic review", isOn: Binding(get: { schedule != nil }, set: { save($0 ? Schedule(hour: 22, weekday: nil) : nil) })
                )
                .toggleStyle(.switch)
                .accessibilityIdentifier("sessions:auto")
            }
            .fixedSize()
            .disabled(covered != nil || reviews.state == nil || reviews.isWorking(.schedule))
            if covered != nil {
                Text("Enabled for this Mac").font(.callout).foregroundStyle(.supportingText)
            } else if let problem = reviews.errors[.schedule] ?? reviews.center.problem {
                Text(verbatim: problem).font(.callout).foregroundStyle(.supportingText)
            }
        }
    }

    /// Always displays the run time on the hour in local time.
    private func timeMenu(_ schedule: Schedule) -> some View {
        let days = Calendar(identifier: .gregorian).localizedWeekdays
        return Menu {
            Picker(
                "Repeat",
                selection: Binding(
                    get: { schedule.weekday ?? 0 }, set: { save(Schedule(hour: schedule.hour, weekday: $0 == 0 ? nil : $0)) })
            ) {
                ForEach(days.indices, id: \.self) { day in Text(verbatim: days[day]).tag(UInt32(day)) }
            }
            Picker("Time", selection: Binding(get: { schedule.hour }, set: { save(Schedule(hour: $0, weekday: schedule.weekday)) })) {
                ForEach(0..<24, id: \.self) { hour in
                    Text(verbatim: String(format: "%02d:00", hour)).tag(UInt32(hour))
                }
            }
        } label: {
            Text(verbatim: "\(days[Int(schedule.weekday ?? 0)]) \(String(format: "%02d:00", schedule.hour))")
        }
        .menuStyle(.button)
        .accessibilityIdentifier("sessions:auto-time")
    }

    /// Waits for the backend to send the effective time after saving.
    private func save(_ schedule: Schedule?) {
        let client = model.place.tool.flatMap { model.clients[$0] }
        model.reviews.perform(.schedule, scheduleEnabled: schedule != nil) { improve, place in
            try improve.setSchedule(place: place, schedule: schedule, client: client)
        }
    }
}

extension Calendar {
    /// Starts the menu with the daily option, followed by Monday through Sunday.
    fileprivate var localizedWeekdays: [String] {
        var calendar = self
        calendar.locale = .current
        let names = calendar.standaloneWeekdaySymbols
        return [String(localized: "Every day")] + names.dropFirst() + [names[0]]
    }
}
