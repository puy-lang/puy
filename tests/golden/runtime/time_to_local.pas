program TimeToLocal;

// Puy.Time's TInstantZoneHelper from an instant: the local time, the offset, whether it is
// daylight saving time and the RFC 3339 text with the offset, around the changes of
// America/New_York, Europe/London, Europe/Dublin (daylight saving time behind standard time)
// and Australia/Lord_Howe (30 minutes), the instants that share a local time, the fraction of
// a second, and an offset with seconds (rounded to the minute in the text).

uses
  System.SysUtils, System.DateUtils, Puy.Time;

procedure Show(const Zone, S: string);
begin
  var Z := TTimeZone.FromName(Zone);
  var I := TInstant.Parse(S);
  WriteLn(Zone, ' ', S, ' -> ', FormatDateTime('yyyy-mm-dd hh:nn:ss.zzz', I.ToLocal(Z)), ' ',
    Round(I.UtcOffset(Z).TotalSeconds), ' ', I.IsDaylightTime(Z), ' ', I.ToZonedString(Z));
end;

begin
  Show('Asia/Tokyo', '2026-12-01T03:00:00Z');
  Show('UTC', '2026-12-01T03:00:00Z');
  // The clocks go forward at 07:00Z (02:00 EST to 03:00 EDT) and back at 06:00Z
  Show('America/New_York', '2026-03-08T06:59:59.999Z');
  Show('America/New_York', '2026-03-08T07:00:00Z');
  Show('America/New_York', '2026-11-01T05:30:00Z');
  Show('America/New_York', '2026-11-01T05:59:59.999Z');
  Show('America/New_York', '2026-11-01T06:00:00Z');
  Show('America/New_York', '2026-11-01T06:30:00Z');
  Show('Europe/London', '2026-03-29T00:59:59Z');
  Show('Europe/London', '2026-03-29T01:00:00Z');
  Show('Europe/London', '2026-10-25T00:30:00Z');
  Show('Europe/London', '2026-10-25T01:30:00Z');
  // Winter (GMT) is the daylight saving time of the data, summer (IST) its standard time
  Show('Europe/Dublin', '2026-03-29T00:30:00Z');
  Show('Europe/Dublin', '2026-03-29T01:30:00Z');
  Show('Europe/Dublin', '2026-10-25T00:30:00Z');
  Show('Europe/Dublin', '2026-10-25T01:30:00Z');
  // +10:30 and +11: forward at 02:00 local (15:30Z), back at 02:00 local (15:00Z)
  Show('Australia/Lord_Howe', '2026-10-03T15:29:59Z');
  Show('Australia/Lord_Howe', '2026-10-03T15:30:00Z');
  Show('Australia/Lord_Howe', '2026-04-04T14:45:00Z');
  Show('Australia/Lord_Howe', '2026-04-04T15:15:00Z');
  // The fraction as TInstant.ToString writes it; the local time cuts below the millisecond
  Show('Asia/Kolkata', '2026-12-01T00:00:00.5Z');
  Show('Asia/Kolkata', '2026-12-01T00:00:00.000123Z');
  Show('Asia/Kolkata', '1970-01-01T00:00:00.123456789Z');
  Show('America/New_York', '1969-12-31T23:59:59.9999Z');
  // Local mean time of New York (-4:56:02) before 1883, and the ends of TInstant's range
  Show('America/New_York', '1880-01-01T12:00:00Z');
  Show('Asia/Tokyo', '2262-04-11T23:47:16.854775807Z');
  Show('America/Los_Angeles', '1677-09-21T00:12:43.145224192Z');
end.
