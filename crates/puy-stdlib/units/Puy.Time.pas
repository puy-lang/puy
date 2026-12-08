unit Puy.Time;

// Instants in a time zone (docs/spec/stdlib/Puy.Time/README.md): TInstantZoneHelper gives a
// TInstant its local time, offset and kind in a TTimeZone of System.DateUtils, and the instant
// of a local time, choosing for a local time that happens twice or not at all. Everything is
// worked out from the public members of TTimeZone, so it works for a program's own zones too.

interface

uses
  System.SysUtils, System.DateUtils;

type
  // For a local time that happens twice (the clocks went back): the earlier instant, the later
  // one, or ELocalTimeError
  TOverlapChoice = (ocEarlier, ocLater, ocRaise);
  // For a local time that does not happen (the clocks went forward): the instant of the local
  // time read with the offset before the change (moved forward by the skipped length), or
  // ELocalTimeError
  TGapChoice = (gcShiftForward, gcRaise);

  // A local time that happens twice or not at all, when FromLocal is asked to raise
  ELocalTimeError = class(Exception);

  TInstantZoneHelper = record helper for TInstant
  public
    // The local time in TTimeZone.Local, or in Zone (milliseconds below cut toward minus
    // infinity)
    function ToLocal: TDateTime; overload;
    function ToLocal(const Zone: TTimeZone): TDateTime; overload;
    // The instant of the local time Value in TTimeZone.Local, or in Zone; ERangeError outside
    // the range of TInstant
    class function FromLocal(const Value: TDateTime): TInstant; overload; static;
    class function FromLocal(const Value: TDateTime; const Zone: TTimeZone;
      Overlap: TOverlapChoice = TOverlapChoice.ocEarlier;
      Gap: TGapChoice = TGapChoice.gcShiftForward): TInstant; overload; static;
    // The offset from UTC in Zone at the instant (local time = UTC + offset)
    function UtcOffset(const Zone: TTimeZone): TTimeSpan;
    // Whether the instant is in daylight saving time in Zone
    function IsDaylightTime(const Zone: TTimeZone): Boolean;
    // RFC 3339 with the offset in Zone (2026-12-01T12:00:00+09:00); an offset with seconds is
    // rounded to the minute, and the local time is the one of that offset
    function ToZonedString(const Zone: TTimeZone): string;
  end;

implementation

uses
  System.Math, System.SysUtils.Native;

const
  TmUnixMillis: Int64 = Int64(UnixDateDelta) * 86400000;

function TmFloorDiv(const A, B: Int64): Int64;
begin
  Result := A div B;
  if (A mod B <> 0) and ((A < 0) <> (B < 0)) then
    Dec(Result);
end;

// The Unix milliseconds of the calendar fields of a TDateTime read as UTC (as DecodeDate and
// DecodeTime read it, rounded to the millisecond); ERangeError outside the years 1 to 9999 (from
// DayOfWeek).
function TmToMillis(const Value: TDateTime): Int64;
begin
  Result := MillisOfDateTime(Value);
  // Low(Int64) outside the years 1 to 9999 (and for NaN): the exception of System.SysUtils, which
  // DayOfWeek raises for the same value
  if Result = Low(Int64) then
    DayOfWeek(Value);
  Result := Result - TmUnixMillis;
end;

// The TDateTime of the calendar fields of Unix milliseconds.
function TmFromMillis(const Millis: Int64): TDateTime;
begin
  Result := DateTimeOfMillis(Millis + TmUnixMillis);
end;

// The offset in milliseconds of Zone at the instant of Unix milliseconds Millis.
function TmOffsetAt(const Zone: TTimeZone; const Millis: Int64): Int64;
begin
  Result := TmToMillis(Zone.ToLocalTime(TmFromMillis(Millis))) - Millis;
end;

function TmOffsetMillis(const Span: TTimeSpan): Int64;
begin
  Result := Span.Ticks div TTimeSpan.TicksPerMillisecond;
end;

function TmStamp(const Millis: Int64): string;
begin
  Result := FormatDateTime('yyyy-mm-dd hh:nn:ss', TmFromMillis(Millis));
  if TmFloorDiv(Millis, 1000) * 1000 <> Millis then
    Result := Result + FormatDateTime('.zzz', TmFromMillis(Millis));
end;

// Raises ELocalTimeError for the local time Local (Unix milliseconds of its fields) that the
// change of Zone's offset from Before to After (milliseconds) skips or repeats. The change is at
// an instant of (Local - max, Local - min]: found by halving, as the first instant whose offset
// is not Before.
procedure TmRaise(const Zone: TTimeZone; const Local: Int64; const Before, After: Int64);
begin
  var Where := 'the time zone';
  if Zone.Name <> '' then
    Where := Zone.Name;
  var Message := 'the local time ' + TmStamp(Local);
  // A zone whose answers do not show the change
  if Before = After then
    raise ELocalTimeError.Create(Message + ' does not happen in ' + Where);
  var Low := Local - Max(Before, After) - 1;
  var High := Local - Min(Before, After);
  while High - Low > 1 do
  begin
    var Mid := Low + (High - Low) div 2;
    if TmOffsetAt(Zone, Mid) = Before then
      Low := Mid
    else
      High := Mid;
  end;
  if After > Before then
    Message := Message + ' does not happen in ' + Where + ' (the clocks go forward from '
  else
    Message := Message + ' happens twice in ' + Where + ' (the clocks go back from ';
  raise ELocalTimeError.Create(Message + TmStamp(High + Before) + ' to ' +
    TmStamp(High + After) + ')');
end;

{ TInstantZoneHelper }

function TInstantZoneHelper.ToLocal: TDateTime;
begin
  Result := ToLocal(TTimeZone.Local);
end;

function TInstantZoneHelper.ToLocal(const Zone: TTimeZone): TDateTime;
begin
  var Millis := ToUnixMillis;
  Result := TmFromMillis(Millis + TmOffsetAt(Zone, Millis));
end;

class function TInstantZoneHelper.FromLocal(const Value: TDateTime): TInstant;
begin
  Result := FromLocal(Value, TTimeZone.Local);
end;

class function TInstantZoneHelper.FromLocal(const Value: TDateTime; const Zone: TTimeZone;
  Overlap: TOverlapChoice; Gap: TGapChoice): TInstant;
begin
  // A day of slack: the local time of an instant at either end of the range is outside it
  if not ((Value > EncodeDate(1677, 9, 20)) and (Value < EncodeDate(2262, 4, 13))) then
    raise ERangeError.Create('TInstant value out of range (1677-09-21 to 2262-04-11)');
  var Local := TmToMillis(Value);
  var Offset: Int64 := 0;
  case Zone.GetLocalTimeType(Value) of
    TLocalTimeType.lttAmbiguous:
      begin
        // The earlier instant has the larger offset
        var A := TmOffsetMillis(Zone.GetUtcOffset(Value, True));
        var B := TmOffsetMillis(Zone.GetUtcOffset(Value, False));
        var Earlier := A;
        var Later := B;
        if B > A then
        begin
          Earlier := B;
          Later := A;
        end;
        case Overlap of
          TOverlapChoice.ocEarlier: Offset := Earlier;
          TOverlapChoice.ocLater: Offset := Later;
        else
          TmRaise(Zone, Local, Earlier, Later);
        end;
      end;
    TLocalTimeType.lttInvalid:
      begin
        // The offsets before and after the change: each reads Value as an instant whose offset
        // is the other one
        var Before := TmOffsetAt(Zone, Local);
        var After := Before;
        var Found := False;
        for var I := 1 to 8 do
        begin
          var Next := TmOffsetAt(Zone, Local - Before);
          if (Next <> Before) and (TmOffsetAt(Zone, Local - Next) = Before) then
          begin
            After := Next;
            Found := True;
            Break;
          end;
          Before := Next;
        end;
        if After < Before then
        begin
          var T := Before;
          Before := After;
          After := T;
        end;
        if (Gap = TGapChoice.gcRaise) or not Found then
          TmRaise(Zone, Local, Before, After);
        Offset := Before;
      end;
  else
    Offset := TmOffsetMillis(Zone.GetUtcOffset(Value));
  end;
  Result := TInstant.FromUnixMillis(Local - Offset);
end;

function TInstantZoneHelper.UtcOffset(const Zone: TTimeZone): TTimeSpan;
begin
  Result := TTimeSpan.FromTicks(TmOffsetAt(Zone, ToUnixMillis) * TTimeSpan.TicksPerMillisecond);
end;

function TInstantZoneHelper.IsDaylightTime(const Zone: TTimeZone): Boolean;
begin
  var Millis := ToUnixMillis;
  var Offset := TmOffsetAt(Zone, Millis);
  var Local := TmFromMillis(Millis + Offset);
  if Zone.GetLocalTimeType(Local) <> TLocalTimeType.lttAmbiguous then
    Exit(Zone.IsDaylightTime(Local));
  // A local time that happens twice: the earlier instant is of the time before the overlap, the
  // later one of the time after it; ask a local time outside it, the length of the overlap away
  var A := TmOffsetMillis(Zone.GetUtcOffset(Local, True));
  var B := TmOffsetMillis(Zone.GetUtcOffset(Local, False));
  var Width := Abs(A - B);
  if Offset = Max(A, B) then
    Result := Zone.IsDaylightTime(TmFromMillis(Millis + Offset - Width))
  else
    Result := Zone.IsDaylightTime(TmFromMillis(Millis + Offset + Width));
end;

function TInstantZoneHelper.ToZonedString(const Zone: TTimeZone): string;
begin
  var Millis := ToUnixMillis;
  // Rounded to the minute, half away from zero
  var Seconds := TmFloorDiv(TmOffsetAt(Zone, Millis), 1000);
  var Minutes := (Abs(Seconds) + 30) div 60;
  if Seconds < 0 then
    Minutes := -Minutes;
  var Second := TmFloorDiv(Millis, 1000);
  Result := FormatDateTime('yyyy-mm-dd"T"hh:nn:ss',
    TmFromMillis((Second + Minutes * 60) * 1000));
  // The fraction as TInstant.ToString writes it
  var Nanos := ToUnixNanos mod 1000000000;
  if Nanos < 0 then
    Nanos := Nanos + 1000000000;
  if Nanos <> 0 then
  begin
    var Digits := Format('%.9d', [Nanos]);
    if Nanos mod 1000000 = 0 then
      Digits := Copy(Digits, 1, 3)
    else if Nanos mod 1000 = 0 then
      Digits := Copy(Digits, 1, 6);
    Result := Result + '.' + Digits;
  end;
  if Minutes < 0 then
    Result := Result + '-'
  else
    Result := Result + '+';
  Result := Result + Format('%.2d:%.2d', [Abs(Minutes) div 60, Abs(Minutes) mod 60]);
end;

end.
