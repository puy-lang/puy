// puy-test: clock=1795178096789123456, tz=Not/AZone, tz-offset=3600, tz-change=1774746000000000000:7200, tz-change=1792890000000000000:3600
program TimeZoneLocalOffsets;

// A current time zone the bundled data lacks leaves TTimeZone.Local to the host's offsets
// (+1:00, +2:00 from 2026-03-29T01:00:00Z, +1:00 again from 2026-10-25T01:00:00Z): no name,
// standard time the smaller offset of 1 January and 1 July, the skipped and the repeated hour
// from the offsets a day before and after.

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
    var OffsetF := Round(Z.GetUtcOffset(L, True).TotalSeconds);
    WriteLn(' offset ', Offset, ' ', OffsetF, ' utc ', Stamp(Z.ToUniversalTime(L)));
  except
    on E: ELocalTimeInvalid do
      WriteLn(' ', E.ClassName);
  end;
end;

begin
  WriteLn('[', TTimeZone.Local.ID, '] [', TTimeZone.Local.Name, '] ', TTimeZone.Local.IsDefault,
    ' [', TTimeZone.Local.DisplayName, ']');
  ShowLocal(EncodeDateTime(2026, 1, 15, 12, 0, 0, 0));
  ShowLocal(EncodeDateTime(2026, 7, 1, 12, 0, 0, 0));
  ShowLocal(EncodeDateTime(2026, 3, 29, 2, 30, 0, 0));
  ShowLocal(EncodeDateTime(2026, 10, 25, 2, 30, 0, 0));
  WriteLn(Stamp(UniversalTimeToLocal(EncodeDateTime(2026, 10, 25, 0, 30, 0, 0))));
  WriteLn(Stamp(UniversalTimeToLocal(EncodeDateTime(2026, 10, 25, 1, 30, 0, 0))));
end.
