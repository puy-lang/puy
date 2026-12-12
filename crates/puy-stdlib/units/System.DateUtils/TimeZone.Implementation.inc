type
  // A zone of the bundled data, or of a POSIX TZ rule
  TTzBundledZone = class(TTimeZone)
  private
    FID: string;
    FZone: TTzZone;
    function UtcOffsetAt(const ADateTime: TDateTime; out Offset: Int64): Boolean; override;
  protected
    procedure DoGetOffsetsAndType(
      const ADateTime: TDateTime;
      out AOffset, ADstSave: Int64;
      out AType: TLocalTimeType
    ); override;
    function DoGetDisplayName(const ADateTime: TDateTime; const ForceDaylight: Boolean): string;
        override;
    function DoGetID: string; override;
  end;

  // The current time zone when the host gives only its offsets (or none: UTC, IsDefault)
  TTzHostZone = class(TTimeZone)
  private
    function UtcOffsetAt(const ADateTime: TDateTime; out Offset: Int64): Boolean; override;
  protected
    procedure DoGetOffsetsAndType(
      const ADateTime: TDateTime;
      out AOffset, ADstSave: Int64;
      out AType: TLocalTimeType
    ); override;
    function DoGetDisplayName(const ADateTime: TDateTime; const ForceDaylight: Boolean): string;
        override;
    function DoGetID: string; override;
  end;

var
  // The zones the runtime owns (FromName, Local), by a key: the name of a zone of the data,
  // or #posix:<rule>, #host, #default
  TzKeys: TArray<string>;
  TzZones: TArray<TTimeZone>;

// The Unix seconds of the calendar fields of ADateTime read as UTC (toward minus infinity).
function TzLocalSeconds(const ADateTime: TDateTime): Int64;
begin
  Result := DuFloorDiv(DuToMillis(ADateTime) - Int64(UnixDateDelta) * MSecsPerDay, MSecsPerSec);
end;

// ADateTime moved by Seconds.
function TzShift(const ADateTime: TDateTime; const Seconds: Int64): TDateTime;
begin
  Result := DuFromMillis(DuToMillis(ADateTime) + Seconds * MSecsPerSec);
end;

// The zone the runtime keeps under Key, or nil.
function TzFind(const Key: string): TTimeZone;
begin
  Result := nil;
  for var I := 0 to High(TzKeys) do
    if TzKeys[I] = Key then
      Exit(TzZones[I]);
end;

// The zones the runtime owns are freed with the unit (TimeZone.Finalization.inc).
procedure TzFreeAll;
begin
  for var Z in TzZones do
    Z.Free;
  TzZones := nil;
  TzKeys := nil;
end;

function TzKeep(const Key: string; Zone: TTimeZone): TTimeZone;
begin
  TzKeys := TzKeys + [Key];
  TzZones := TzZones + [Zone];
  Result := Zone;
end;

function TzBundled(const Key, ID: string; Zone: TTzZone): TTimeZone;
begin
  var Z := TTzBundledZone.Create;
  Z.FID := ID;
  Z.FZone := Zone;
  Result := TzKeep(Key, Z);
end;

{ TTzBundledZone }

procedure TTzBundledZone.DoGetOffsetsAndType(
  const ADateTime: TDateTime;
  out AOffset, ADstSave: Int64;
  out AType: TLocalTimeType
);
begin
  var R := FZone.Offsets(TzLocalSeconds(ADateTime));
  AOffset := R.Offset;
  ADstSave := R.DstSave;
  AType := TLocalTimeType(R.Kind);
end;

function TTzBundledZone.DoGetDisplayName(
  const ADateTime: TDateTime;
  const ForceDaylight: Boolean
): string;
begin
  Result := FZone.Abbreviation(TzLocalSeconds(ADateTime), ForceDaylight);
end;

function TTzBundledZone.UtcOffsetAt(const ADateTime: TDateTime; out Offset: Int64): Boolean;
begin
  // TzLocalSeconds only reads the calendar fields as Unix seconds; here they are of UTC
  Offset := FZone.OffsetAt(TzLocalSeconds(ADateTime));
  Result := True;
end;

function TTzBundledZone.DoGetID: string;
begin
  Result := FID;
end;

{ TTzHostZone }

procedure TTzHostZone.DoGetOffsetsAndType(
  const ADateTime: TDateTime;
  out AOffset, ADstSave: Int64;
  out AType: TLocalTimeType
);
begin
  AOffset := 0;
  ADstSave := 0;
  AType := TLocalTimeType.lttStandard;
  if IsDefault then
    Exit;
  // The offsets a day before and after; an instant whose local time is ADateTime has one of
  // them (the host changes its offset at most once a day)
  var Millis := DuToMillis(ADateTime);
  var A := DuOffsetAtUtc(Millis - MSecsPerDay);
  var B := DuOffsetAtUtc(Millis + MSecsPerDay);
  var AFits := DuOffsetAtUtc(Millis - A * MSecsPerSec) = A;
  var BFits := DuOffsetAtUtc(Millis - B * MSecsPerSec) = B;
  if (AFits and BFits and (A <> B)) or (not AFits and not BFits) then
  begin
    // Twice (the clocks went back) or never (they went forward): the smaller offset is
    // standard time
    AOffset := A;
    ADstSave := B - A;
    if B < A then
    begin
      AOffset := B;
      ADstSave := A - B;
    end;
    if AFits then
      AType := TLocalTimeType.lttAmbiguous
    else
      AType := TLocalTimeType.lttInvalid;
  end
  else
  begin
    var Offset := B;
    if AFits then
      Offset := A;
    // Standard time is the smaller of the offsets of 1 January and 1 July of the year
    var Year := ADateTime.Year;
    var Jan := DuOffsetAtUtc(Trunc(EncodeDate(Year, 1, 1)) * Int64(MSecsPerDay));
    var Jul := DuOffsetAtUtc(Trunc(EncodeDate(Year, 7, 1)) * Int64(MSecsPerDay));
    AOffset := Jan;
    if Jul < AOffset then
      AOffset := Jul;
    if Offset < AOffset then
      AOffset := Offset;
    ADstSave := Offset - AOffset;
    if ADstSave <> 0 then
      AType := TLocalTimeType.lttDaylight;
  end;
end;

function TTzHostZone.UtcOffsetAt(const ADateTime: TDateTime; out Offset: Int64): Boolean;
begin
  Offset := 0;
  if not IsDefault then
    Offset := DuOffsetAtUtc(DuToMillis(ADateTime));
  Result := True;
end;

function TTzHostZone.DoGetDisplayName(
  const ADateTime: TDateTime;
  const ForceDaylight: Boolean
): string;
begin
  if IsDefault then
    Result := 'UTC'
  else
    Result := '';
end;

function TTzHostZone.DoGetID: string;
begin
  Result := '';
end;

{ TTimeZone }

function TTimeZone.Query(const ADateTime: TDateTime; NoInvalid: Boolean): TQuery;
begin
  Result := Default(TQuery);
  DoGetOffsetsAndType(ADateTime, Result.Offset, Result.DstSave, Result.Kind);
  if NoInvalid and (Result.Kind = TLocalTimeType.lttInvalid) then
    raise ELocalTimeInvalid.Create(
      'the local time ' +
          FormatDateTime('yyyy-mm-dd hh:nn:ss.zzz', ADateTime) +
          ' does not happen in the time zone' +
          ' (the clocks go forward over it)'
    );
end;

function TTimeZone.OffsetSeconds(
  const ADateTime: TDateTime;
  const ForceDaylight: Boolean
): Int64;
begin
  var Q := Query(ADateTime, True);
  Result := Q.Offset;
  if (Q.Kind = TLocalTimeType.lttDaylight) or
      ((Q.Kind = TLocalTimeType.lttAmbiguous) and ForceDaylight) then
    Result := Q.Offset + Q.DstSave;
end;

function TTimeZone.GetUtcOffset(
  const ADateTime: TDateTime;
  const ForceDaylight: Boolean
): TTimeSpan;
begin
  Result := TTimeSpan.FromTicks(
    OffsetSeconds(ADateTime, ForceDaylight) *
        TTimeSpan.TicksPerSecond
  );
end;

function TTimeZone.ToUniversalTime(
  const ADateTime: TDateTime;
  const ForceDaylight: Boolean
): TDateTime;
begin
  Result := TzShift(ADateTime, -OffsetSeconds(ADateTime, ForceDaylight));
end;

function TTimeZone.UtcOffsetAt(const ADateTime: TDateTime; out Offset: Int64): Boolean;
begin
  Offset := 0;
  Result := False;
end;

function TTimeZone.ToLocalTime(const ADateTime: TDateTime): TDateTime;
begin
  // The zones of the data and of the host know the offset of an instant; Delphi's rule below
  // is wrong for them around a change of standard time (Europe/Moscow 2011) or of daylight
  // saving time behind standard time (Europe/Dublin)
  var Exact: Int64;
  if UtcOffsetAt(ADateTime, Exact) then
    Exit(TzShift(ADateTime, Exact));
  // Standard time of the zone asked at the same digits, then the daylight saving time of the
  // local time that gives (a skipped time moves forward; a time that happens twice stays
  // standard time)
  Result := TzShift(ADateTime, Query(ADateTime, False).Offset);
  var Q := Query(Result, False);
  if (Q.Kind = TLocalTimeType.lttDaylight) or (Q.Kind = TLocalTimeType.lttInvalid) then
    Result := TzShift(Result, Q.DstSave);
end;

function TTimeZone.GetDisplayName(
  const ADateTime: TDateTime;
  const ForceDaylight: Boolean
): string;
begin
  Query(ADateTime, True);
  Result := DoGetDisplayName(ADateTime, ForceDaylight);
end;

function TTimeZone.GetAbbreviation(
  const ADateTime: TDateTime;
  const ForceDaylight: Boolean
): string;
begin
  var Offset := OffsetSeconds(ADateTime, ForceDaylight);
  Result := 'GMT';
  if Offset = 0 then
    Exit;
  if Offset < 0 then
    Result := Result + '-'
  else
    Result := Result + '+';
  var Minutes := Abs(Offset) div 60;
  Result := Result + DuPad(Minutes div 60, 2);
  if Minutes mod 60 <> 0 then
    Result := Result + ':' + DuPad(Minutes mod 60, 2);
end;

function TTimeZone.GetLocalTimeType(const ADateTime: TDateTime): TLocalTimeType;
begin
  Result := Query(ADateTime, False).Kind;
end;

function TTimeZone.IsStandardTime(
  const ADateTime: TDateTime;
  const ForceDaylight: Boolean
): Boolean;
begin
  case GetLocalTimeType(ADateTime) of
    TLocalTimeType.lttStandard: Result := True;
    TLocalTimeType.lttAmbiguous: Result := not ForceDaylight;
  else
    Result := False;
  end;
end;

function TTimeZone.IsInvalidTime(const ADateTime: TDateTime): Boolean;
begin
  Result := GetLocalTimeType(ADateTime) = TLocalTimeType.lttInvalid;
end;

function TTimeZone.IsAmbiguousTime(const ADateTime: TDateTime): Boolean;
begin
  Result := GetLocalTimeType(ADateTime) = TLocalTimeType.lttAmbiguous;
end;

function TTimeZone.IsDaylightTime(
  const ADateTime: TDateTime;
  const ForceDaylight: Boolean
): Boolean;
begin
  case GetLocalTimeType(ADateTime) of
    TLocalTimeType.lttDaylight: Result := True;
    TLocalTimeType.lttAmbiguous: Result := ForceDaylight;
  else
    Result := False;
  end;
end;

function TTimeZone.GetID: string;
begin
  Result := DoGetID;
end;

function TTimeZone.GetDisplayNameNow: string;
begin
  Result := GetDisplayName(Now);
end;

function TTimeZone.GetAbbreviationNow: string;
begin
  Result := GetAbbreviation(Now);
end;

function TTimeZone.GetUtcOffsetNow: TTimeSpan;
begin
  Result := GetUtcOffset(Now);
end;

class function TTimeZone.GetLocal: TTimeZone;
begin
  // Asked each time: TTestClock.SetLocalZone can change it
  var L := System.DateUtils.Native.LocalZone;
  case L.Kind of
    0: Result := FromName(L.Text);
    1:
    begin
      Result := TzFind('#posix:' + L.Text);
      if Result = nil then
        Result := TzBundled('#posix:' + L.Text, L.Text, TTzZone.FromPosix(L.Text));
    end;
    2:
    begin
      Result := TzFind('#host');
      if Result = nil then
        Result := TzKeep('#host', TTzHostZone.Create);
    end;
  else
    Result := TzFind('#default');
    if Result = nil then
    begin
      Result := TzKeep('#default', TTzHostZone.Create);
      Result.FIsDefault := True;
    end;
  end;
end;

class function TTimeZone.FromName(const Name: string): TTimeZone;
begin
  if not TryFromName(Name, Result) then
  begin
    var Message := System.DateUtils.Native.ZoneInvalidMessage(Name);
    if Message = '' then
    begin
      Message := 'no time zone is named ''' + Name + '''';
      var Suggestion := System.DateUtils.Native.ZoneSuggestion(Name);
      if Suggestion <> '' then
        Message := Message + '; did you mean ''' + Suggestion + '''?';
    end;
    raise ETimeZoneNotFound.Create(Message);
  end;
end;

class function TTimeZone.TryFromName(const Name: string; out Zone: TTimeZone): Boolean;
begin
  // A name that starts with # would be one of the keys of TzKeys of the other zones
  Zone := nil;
  if (Name = '') or (Name[1] = '#') then
    Exit(False);
  Zone := TzFind(Name);
  if Zone = nil then
  begin
    if not System.DateUtils.Native.ZoneExists(Name) then
      Exit(False);
    Zone := TzBundled(Name, Name, TTzZone.Create(Name));
  end;
  Result := True;
end;

class function TTimeZone.Utc: TTimeZone;
begin
  Result := FromName('UTC');
end;

class function TTimeZone.Names: TArray<string>;
begin
  Result := System.DateUtils.Native.ZoneNames;
end;

class function TTimeZone.DataVersion: string;
begin
  Result := System.DateUtils.Native.DataVersion;
end;

function LocalTimeToUniversal(const ADateTime: TDateTime): TDateTime;
begin
  Result := TTimeZone.Local.ToUniversalTime(ADateTime);
end;

function LocalTimeToUniversal(const ADateTime: TDateTime; const AOffset: TTimeSpan): TDateTime;
begin
  Result := DuFromMillis(DuToMillis(ADateTime) - AOffset.Ticks div TTimeSpan.TicksPerMillisecond);
end;

function UniversalTimeToLocal(const ADateTime: TDateTime): TDateTime;
begin
  Result := TTimeZone.Local.ToLocalTime(ADateTime);
end;

function UniversalTimeToLocal(const ADateTime: TDateTime; const AOffset: TTimeSpan): TDateTime;
begin
  Result := DuFromMillis(DuToMillis(ADateTime) + AOffset.Ticks div TTimeSpan.TicksPerMillisecond);
end;
