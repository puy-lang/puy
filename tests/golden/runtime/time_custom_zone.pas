program TimeCustomZone;

// Puy.Time on a program's own TTimeZone (a fixed rule: standard time -05:00, daylight saving
// time +1:00 from 2026-03-08 03:00 to 2026-11-01 01:00): the helper asks only the public
// members, so the local times, the skipped and the repeated local times and the message of
// ELocalTimeError (with the ID of the zone) work as for the zones of the data.

uses
  System.SysUtils, System.DateUtils, Puy.Time;

type
  TRuleZone = class(TTimeZone)
  protected
    procedure DoGetOffsetsAndType(const ADateTime: TDateTime; out AOffset, ADstSave: Int64;
      out AType: TLocalTimeType); override;
    function DoGetDisplayName(const ADateTime: TDateTime; const ForceDaylight: Boolean): string;
      override;
    function DoGetID: string; override;
  end;

procedure TRuleZone.DoGetOffsetsAndType(const ADateTime: TDateTime; out AOffset,
  ADstSave: Int64; out AType: TLocalTimeType);
begin
  AOffset := -18000;
  ADstSave := 3600;
  if (ADateTime >= EncodeDateTime(2026, 3, 8, 2, 0, 0, 0)) and
    (ADateTime < EncodeDateTime(2026, 3, 8, 3, 0, 0, 0)) then
    AType := TLocalTimeType.lttInvalid
  else if (ADateTime >= EncodeDateTime(2026, 3, 8, 3, 0, 0, 0)) and
    (ADateTime < EncodeDateTime(2026, 11, 1, 1, 0, 0, 0)) then
    AType := TLocalTimeType.lttDaylight
  else if (ADateTime >= EncodeDateTime(2026, 11, 1, 1, 0, 0, 0)) and
    (ADateTime < EncodeDateTime(2026, 11, 1, 2, 0, 0, 0)) then
    AType := TLocalTimeType.lttAmbiguous
  else
  begin
    AType := TLocalTimeType.lttStandard;
    ADstSave := 0;
  end;
end;

function TRuleZone.DoGetDisplayName(const ADateTime: TDateTime;
  const ForceDaylight: Boolean): string;
begin
  Result := 'Rule';
end;

function TRuleZone.DoGetID: string;
begin
  Result := 'Rule/Zone';
end;

procedure ShowUtc(Z: TTimeZone; const S: string);
begin
  var I := TInstant.Parse(S);
  WriteLn(S, ' -> ', FormatDateTime('yyyy-mm-dd hh:nn:ss.zzz', I.ToLocal(Z)), ' ',
    Round(I.UtcOffset(Z).TotalSeconds), ' ', I.IsDaylightTime(Z), ' ', I.ToZonedString(Z));
end;

procedure ShowLocal(Z: TTimeZone; const DT: TDateTime);
begin
  Write(FormatDateTime('yyyy-mm-dd hh:nn:ss', DT), ': ', TInstant.FromLocal(DT, Z).ToString, ' ',
    TInstant.FromLocal(DT, Z, TOverlapChoice.ocLater).ToString);
  try
    WriteLn(' ', TInstant.FromLocal(DT, Z, TOverlapChoice.ocRaise, TGapChoice.gcRaise).ToString);
  except
    on E: ELocalTimeError do
      WriteLn(' ', E.Message);
  end;
end;

begin
  var Z := TRuleZone.Create;
  ShowUtc(Z, '2026-01-15T17:00:00Z');
  ShowUtc(Z, '2026-03-08T07:00:00Z');
  ShowUtc(Z, '2026-11-01T05:30:00Z');
  ShowUtc(Z, '2026-11-01T06:30:00Z');
  ShowLocal(Z, EncodeDateTime(2026, 1, 15, 12, 0, 0, 0));
  ShowLocal(Z, EncodeDateTime(2026, 3, 8, 2, 30, 0, 0));
  ShowLocal(Z, EncodeDateTime(2026, 7, 1, 12, 0, 0, 0));
  ShowLocal(Z, EncodeDateTime(2026, 11, 1, 1, 30, 0, 0));
  Z.Free;
end.
