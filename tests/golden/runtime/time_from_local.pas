program TimeFromLocal;

// Puy.Time's TInstant.FromLocal: a local time that happens once, twice (the earlier instant by
// default, the later one with TOverlapChoice.ocLater) and not at all (moved forward by the
// skipped length by default), ELocalTimeError for TOverlapChoice.ocRaise / TGapChoice.gcRaise
// with the local times of the change, at the changes of America/New_York, Europe/London,
// Europe/Dublin and Australia/Lord_Howe, and ERangeError outside the range of TInstant.

uses
  System.SysUtils, System.DateUtils, Puy.Time;

procedure Show(const Zone: string; const DT: TDateTime);
begin
  var Z := TTimeZone.FromName(Zone);
  WriteLn(Zone, ' ', FormatDateTime('yyyy-mm-dd hh:nn:ss.zzz', DT), ': ',
    TInstant.FromLocal(DT, Z).ToString, ' ',
    TInstant.FromLocal(DT, Z, TOverlapChoice.ocLater).ToString);
  try
    WriteLn('  ', TInstant.FromLocal(DT, Z, TOverlapChoice.ocRaise, TGapChoice.gcRaise).ToString);
  except
    on E: ELocalTimeError do
      WriteLn('  ', E.ClassName, ' < ', E.ClassParent.ClassName, ': ', E.Message);
  end;
end;

procedure ShowRange(const DT: TDateTime);
begin
  try
    WriteLn(TInstant.FromLocal(DT, TTimeZone.FromName('Asia/Tokyo')).ToString);
  except
    on E: ERangeError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  Show('Asia/Tokyo', EncodeDateTime(2026, 12, 1, 12, 0, 0, 0));
  Show('America/New_York', EncodeDateTime(2026, 3, 8, 1, 59, 59, 999));
  Show('America/New_York', EncodeDateTime(2026, 3, 8, 2, 0, 0, 0));
  Show('America/New_York', EncodeDateTime(2026, 3, 8, 2, 30, 0, 0));
  Show('America/New_York', EncodeDateTime(2026, 3, 8, 3, 0, 0, 0));
  Show('America/New_York', EncodeDateTime(2026, 11, 1, 0, 59, 59, 999));
  Show('America/New_York', EncodeDateTime(2026, 11, 1, 1, 0, 0, 0));
  Show('America/New_York', EncodeDateTime(2026, 11, 1, 1, 30, 0, 250));
  Show('America/New_York', EncodeDateTime(2026, 11, 1, 2, 0, 0, 0));
  Show('Europe/London', EncodeDateTime(2026, 3, 29, 1, 30, 0, 0));
  Show('Europe/London', EncodeDateTime(2026, 10, 25, 1, 30, 0, 0));
  Show('Europe/Dublin', EncodeDateTime(2026, 3, 29, 1, 30, 0, 0));
  Show('Europe/Dublin', EncodeDateTime(2026, 10, 25, 1, 30, 0, 0));
  Show('Australia/Lord_Howe', EncodeDateTime(2026, 10, 4, 2, 15, 0, 0));
  Show('Australia/Lord_Howe', EncodeDateTime(2026, 10, 4, 2, 30, 0, 0));
  Show('Australia/Lord_Howe', EncodeDateTime(2026, 4, 5, 1, 45, 0, 0));
  // Samoa skipped 2011-12-30 (-10:00 to +14:00)
  Show('Pacific/Apia', EncodeDateTime(2011, 12, 30, 12, 0, 0, 0));
  ShowRange(EncodeDateTime(2262, 4, 12, 8, 47, 16, 854));
  ShowRange(EncodeDateTime(2262, 4, 12, 8, 47, 16, 855));
  ShowRange(EncodeDateTime(1677, 9, 21, 9, 31, 42, 145));
  ShowRange(EncodeDateTime(1677, 9, 21, 9, 31, 42, 146));
  ShowRange(EncodeDate(1600, 1, 1));
  ShowRange(EncodeDate(9999, 12, 31));
end.
