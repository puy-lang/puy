// puy-test: clock=1795178096789123456, tz-posix=EST5EDT
program TimeZoneLocalPosix;

// A current time zone given as a POSIX TZ rule (TZ=EST5EDT, with the rule of the dates of the
// United States) makes TTimeZone.Local the zone of that rule: the rule is its ID and Name, one
// instance per rule, and the skipped and the repeated hour follow the rule.

uses
  System.SysUtils, System.DateUtils;

function Stamp(const D: TDateTime): string;
begin
  Result := FormatDateTime('yyyy-mm-dd hh:nn:ss.zzz', D);
end;

procedure ShowLocal(const L: TDateTime);
begin
  var Z := TTimeZone.Local;
  Write(Stamp(L), ' type ', Ord(Z.GetLocalTimeType(L)));
  try
    var Offset := Round(Z.GetUtcOffset(L).TotalSeconds);
    WriteLn(' offset ', Offset, ' ', Z.GetDisplayName(L), ' utc ', Stamp(Z.ToUniversalTime(L)));
  except
    on E: ELocalTimeInvalid do
      WriteLn(' ', E.ClassName);
  end;
end;

begin
  var Local := TTimeZone.Local;
  WriteLn(Local.ID, ' ', Local.Name, ' ', Local.IsDefault, ' ', Local = TTimeZone.Local);
  ShowLocal(EncodeDateTime(2026, 1, 15, 12, 0, 0, 0));
  ShowLocal(EncodeDateTime(2026, 7, 1, 12, 0, 0, 0));
  ShowLocal(EncodeDateTime(2026, 3, 8, 2, 30, 0, 0));
  ShowLocal(EncodeDateTime(2026, 11, 1, 1, 30, 0, 0));
  WriteLn(Stamp(UniversalTimeToLocal(EncodeDateTime(2026, 11, 1, 5, 30, 0, 0))));
end.
