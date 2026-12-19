// Appends the lines of Text, broken at CR LF, CR or LF, each as a field named Name.
procedure AppendFieldLines(var Output: string; const Name, Text: string);
begin
  var Start := 1;
  var I := 1;
  while True do
  begin
    if (I > Length(Text)) or (Text[I] = #13) or (Text[I] = #10) then
    begin
      // The reader drops one space after the colon: write none before an empty value
      if I = Start then
        Output := Output + Name + #10
      else
        Output := Output + Name + ' ' + Copy(Text, Start, I - Start) + #10;
      if I > Length(Text) then
        Exit;
      if (Text[I] = #13) and (I < Length(Text)) and (Text[I + 1] = #10) then
        Inc(I);
      Start := I + 1;
    end;
    Inc(I);
  end;
end;

function HasLineBreak(const S: string): Boolean;
begin
  Result := (Pos(#13, S) > 0) or (Pos(#10, S) > 0);
end;

{ TServerSentEvent }

class function TServerSentEvent.Create(
  const Data: string;
  const Event: string;
  const Id: string
): TServerSentEvent;
begin
  Result := Default(TServerSentEvent);
  Result.Event := Event;
  Result.Data := Data;
  Result.Id := Id;
  Result.Retry := -1;
end;

{ TEventStreamWriter }

constructor TEventStreamWriter.Create(const Stream: TStream);
begin
  inherited Create;
  if Stream = nil then
    raise EArgumentNilException.Create('TEventStreamWriter.Create: the stream is nil');
  FStream := Stream;
  FLock := TMutex.Create;
end;

procedure TEventStreamWriter.WriteText(const Text: string);
begin
  var Bytes := TEncoding.UTF8.GetBytes(Text);
  FLock.Acquire;
  try
    FStream.WriteBuffer(Bytes, Length(Bytes));
  finally
    FLock.Release;
  end;
end;

procedure TEventStreamWriter.Send(const Data: string; const Event: string; const Id: string);
begin
  Send(TServerSentEvent.Create(Data, Event, Id));
end;

procedure TEventStreamWriter.Send(const E: TServerSentEvent);
begin
  if HasLineBreak(E.Event) then
    raise EArgumentException.Create('TEventStreamWriter.Send: the event type has a line break');
  if HasLineBreak(E.Id) or (Pos(#0, E.Id) > 0) then
    raise EArgumentException.Create(
      'TEventStreamWriter.Send: the event ID has a line break or NUL'
    );
  if E.Retry < -1 then
    raise EArgumentOutOfRangeException.Create('TEventStreamWriter.Send: Retry must be -1 or more');
  var Text := '';
  if E.Event <> '' then
    Text := 'event: ' + E.Event + #10;
  if E.Id <> '' then
    Text := Text + 'id: ' + E.Id + #10;
  if E.Retry >= 0 then
    Text := Text + 'retry: ' + IntToStr(E.Retry) + #10;
  AppendFieldLines(Text, 'data:', E.Data);
  WriteText(Text + #10);
end;

procedure TEventStreamWriter.Comment(const Text: string);
begin
  var Lines := '';
  AppendFieldLines(Lines, ':', Text);
  WriteText(Lines);
end;
