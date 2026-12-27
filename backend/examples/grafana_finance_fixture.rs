use backend::calculations::{
    finance_report::{Basis, Coverage, Model, PricePeriod, ReportInput, SliceData, build, plan},
    periods,
};
use std::io::{self, Write};

fn main() -> io::Result<()> {
    let input = ReportInput {
        from: "2026-06-01".into(),
        to: "2026-08-31".into(),
        model: Model::SeparateEnergy,
        price_basis: Basis::ExcludingVat,
        price_periods: vec![PricePeriod {
            from: "2026-06-01".into(),
            to: "2026-08-31".into(),
            import_price_eur_kwh: "0.23".into(),
            export_price_eur_kwh: "0.08".into(),
        }],
        prices_confirmed: true,
        billing_period_confirmed: false,
    };
    let slices = plan(&input).expect("valid synthetic tariff");
    let data = slices
        .iter()
        .map(|slice| {
            let period =
                periods::date_range(&slice.from, &slice.to).expect("valid synthetic dates");
            let expected_intervals = ((period.end - period.start).num_minutes() / 15) as usize;
            let (import, export, net, observed_intervals) = match slice.from.as_str() {
                "2026-06-01" => (Some("100"), Some("40"), Some("60"), expected_intervals),
                "2026-07-01" => (Some("0"), Some("0"), Some("0"), expected_intervals),
                "2026-08-01" => (None, None, None, 0),
                _ => unreachable!("one synthetic slice per month"),
            };
            SliceData {
                from: slice.from.clone(),
                to: slice.to.clone(),
                import_kwh: import.map(str::to_owned),
                export_kwh: export.map(str::to_owned),
                net_kwh: net.map(str::to_owned),
                coverage: Coverage {
                    expected_intervals,
                    import_intervals: observed_intervals,
                    export_intervals: observed_intervals,
                    matched_intervals: observed_intervals,
                    ..Coverage::default()
                },
            }
        })
        .collect();
    let report = build(input, &slices, data).expect("valid synthetic measurements");
    let mut output = io::stdout().lock();
    for row in report.months {
        let valuation = row.valuation.expect("monthly separate energy valuation");
        let timestamp = periods::parse_date(&row.from)
            .expect("valid synthetic month")
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp_nanos_opt()
            .unwrap();
        write!(
            output,
            "finance_preview,meter=pilot-1 status=\"{}\"",
            valuation.status
        )?;
        for (field, amount) in [
            ("cost_cents", valuation.import_cost_eur),
            ("revenue_cents", valuation.export_value_eur),
            ("balance_cents", valuation.balance_eur),
        ] {
            if let Some(amount) = amount {
                let cents: i64 = amount
                    .replace('.', "")
                    .parse()
                    .expect("synthetic EUR amount formatted to exactly two decimal places");
                write!(output, ",{field}={cents}i")?;
            }
        }
        writeln!(output, " {timestamp}")?;
    }
    Ok(())
}
