program LocalZone;

// The current time zone is the one `Intl` names (the runner runs with TZ=Asia/Tokyo), and the
// offsets come from the bundled time zone data (docs/design/wasm.md 4.5).

uses System.SysUtils, System.DateUtils;

begin
  WriteLn(TTimeZone.Local.ID);
  var Utc := EncodeDateTime(2026, 1, 15, 3, 0, 0, 0);
  WriteLn(FormatDateTime('yyyy-mm-dd hh:nn', TTimeZone.Local.ToLocalTime(Utc)));
end.
