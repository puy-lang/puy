const
  EventStreamBufferSize = 16384;

{ TEventStreamEnumerator }

function TEventStreamEnumerator.MoveNext: Boolean;
begin
  Result := FReader.Next(FCurrent);
end;

{ TEventStreamReader }

constructor TEventStreamReader.Create(const Stream: TStream);
begin
  inherited Create;
  if Stream = nil then
    raise EArgumentNilException.Create('TEventStreamReader.Create: the stream is nil');
  FStream := Stream;
  FFirstLine := True;
  FRetry := -1;
  FMaxLineSize := 65536;
  FMaxEventSize := 1048576;
end;

procedure TEventStreamReader.SetMaxLineSize(Value: Integer);
begin
  if Value < 1 then
    raise EArgumentOutOfRangeException.Create('TEventStreamReader.MaxLineSize must be 1 or more');
  FMaxLineSize := Value;
end;

procedure TEventStreamReader.SetMaxEventSize(Value: Integer);
begin
  if Value < 1 then
    raise EArgumentOutOfRangeException.Create('TEventStreamReader.MaxEventSize must be 1 or more');
  FMaxEventSize := Value;
end;

function TEventStreamReader.GetEnumerator: TEventStreamEnumerator;
begin
  Result := Default(TEventStreamEnumerator);
  Result.FReader := Self;
end;

procedure TEventStreamReader.Fail(const Msg: string);
begin
  FFailed := True;
  raise EEventStreamError.Create(Msg);
end;

procedure TEventStreamReader.AddToLine(Start, Count: Integer);
begin
  if Count = 0 then
    Exit;
  if FLineCount + Count > FMaxLineSize then
    Fail('a line of the event stream is longer than ' + IntToStr(FMaxLineSize) + ' bytes');
  if FLineCount + Count > Length(FLine) then
    SetLength(FLine, Max(FLineCount + Count, 2 * Length(FLine)));
  BytesCopy(FLine, FLineCount, FBuffer, Start, Count);
  Inc(FLineCount, Count);
end;

// Reads the bytes of the next line into FLine; False at the end of the stream (the bytes of a
// line without its end are dropped).
function TEventStreamReader.ReadLine: Boolean;
begin
  Result := False;
  FLineCount := 0;
  while True do
  begin
    if FStart = FStop then
    begin
      if Length(FBuffer) = 0 then
        SetLength(FBuffer, EventStreamBufferSize);
      FStart := 0;
      FStop := FStream.Read(FBuffer, 0, Length(FBuffer));
      if FStop = 0 then
      begin
        FEnded := True;
        Exit(False);
      end;
    end;
    if FAfterCR then
    begin
      FAfterCR := False;
      if FBuffer[FStart] = 10 then
      begin
        Inc(FStart);
        Continue;
      end;
    end;
    var I := FStart;
    while (I < FStop) and (FBuffer[I] <> 10) and (FBuffer[I] <> 13) do
      Inc(I);
    AddToLine(FStart, I - FStart);
    if I < FStop then
    begin
      FAfterCR := FBuffer[I] = 13;
      FStart := I + 1;
      Exit(True);
    end;
    FStart := FStop;
  end;
end;

function TEventStreamReader.Next(out E: TServerSentEvent): Boolean;
begin
  E := TServerSentEvent.Create('');
  if FFailed then
    raise EEventStreamError.Create('the event stream reader stopped at an earlier error');
  if FEnded then
    Exit(False);
  var Data := '';
  var DataBytes := 0;
  var HasData := False;
  var EventType := '';
  var EventRetry := -1;
  while ReadLine do
  begin
    var Start := 0;
    // A byte order mark starts the stream at most once
    if FFirstLine then
    begin
      FFirstLine := False;
      if (FLineCount >= 3) and (FLine[0] = $EF) and (FLine[1] = $BB) and (FLine[2] = $BF) then
        Start := 3;
    end;
    if Start = FLineCount then
    begin
      // An empty line ends the event; one without data is not dispatched
      if not HasData then
      begin
        EventType := '';
        EventRetry := -1;
        Continue;
      end;
      if EventType = '' then
        EventType := 'message';
      E.Event := EventType;
      E.Data := Data;
      E.Id := FLastEventId;
      E.Retry := EventRetry;
      Exit(True);
    end;
    // A comment
    if FLine[Start] = Ord(':') then
      Continue;
    var Colon := Start;
    while (Colon < FLineCount) and (FLine[Colon] <> Ord(':')) do
      Inc(Colon);
    var Field := TEncoding.UTF8.GetString(FLine, Start, Colon - Start);
    var ValueStart := Min(Colon + 1, FLineCount);
    if (ValueStart < FLineCount) and (FLine[ValueStart] = 32) then
      Inc(ValueStart);
    var ValueCount := FLineCount - ValueStart;
    if Field = 'data' then
    begin
      DataBytes := DataBytes + ValueCount + Ord(HasData);
      if DataBytes > FMaxEventSize then
        Fail('the data of an event is larger than ' + IntToStr(FMaxEventSize) + ' bytes');
      if HasData then
        Data := Data + #10;
      Data := Data + TEncoding.UTF8.GetString(FLine, ValueStart, ValueCount);
      HasData := True;
    end
    else if Field = 'event' then
      EventType := TEncoding.UTF8.GetString(FLine, ValueStart, ValueCount)
    else if Field = 'id' then
    begin
      var Value := TEncoding.UTF8.GetString(FLine, ValueStart, ValueCount);
      if Pos(#0, Value) = 0 then
        FLastEventId := Value;
    end
    else if Field = 'retry' then
    begin
      // Only ASCII digits; a value past High(Integer) is ignored like any other malformed one
      var Value: Int64 := 0;
      var Valid := ValueCount > 0;
      for var I := ValueStart to FLineCount - 1 do
        if (FLine[I] < Ord('0')) or (FLine[I] > Ord('9')) then
          Valid := False
        else if Valid then
        begin
          Value := Value * 10 + (FLine[I] - Ord('0'));
          if Value > High(Integer) then
            Valid := False;
        end;
      if Valid then
      begin
        FRetry := Integer(Value);
        EventRetry := FRetry;
      end;
    end;
  end;
  Result := False;
end;
