const
  OpContinuation = 0;
  OpText = 1;
  OpBinary = 2;
  OpClose = 8;
  OpPing = 9;
  OpPong = 10;
  // The size of the buffer the frames are read through
  ReadBufferSize = 16384;
  // The most payload a control frame (and the reason of a close frame, with its code) has
  MaxControlPayload = 125;

// Whether a close frame may carry Code (RFC 6455 7.4): the codes the RFC defines for sending,
// those IANA registered after it, and those for libraries and applications.
function IsSendableCloseCode(Code: Integer): Boolean;
begin
  Result := ((Code >= 1000) and (Code <= 1003)) or ((Code >= 1007) and (Code <= 1014)) or
      ((Code >= 3000) and (Code <= 4999));
end;

// Whether Bytes[Index..Index + Count - 1] is UTF-8 by the rules of TEncoding.UTF8Strict.
function IsValidUtf8(const Bytes: TBytes; Index, Count: Integer): Boolean;
begin
  Result := Puy.Net.WebSocket.Native.Utf8Prefix(Bytes, Index, Count) = Count;
end;

// The payload of a close frame: the code, big-endian, then the reason.
function ClosePayload(Code: Word; const Reason: TBytes): TBytes;
begin
  SetLength(Result, 2 + Length(Reason));
  Result[0] := Byte(Code shr 8);
  Result[1] := Byte(Code and $FF);
  if Length(Reason) > 0 then
    BytesCopy(Result, 2, Reason, 0, Length(Reason));
end;

// Checks the settings of a connection (docs/spec/stdlib/Puy.Net.WebSocket/README.md 2).
procedure CheckWebSocketOptions(const Options: TWebSocketOptions);
begin
  if Options.MaxMessageSize < MaxControlPayload then
    raise EArgumentOutOfRangeException.Create(
      'TWebSocketOptions.MaxMessageSize: the size must be 125 or more'
    );
  if Options.PingInterval < 0 then
    raise EArgumentOutOfRangeException.Create('TWebSocketOptions.PingInterval must be 0 or more');
  if Options.PongTimeout < -1 then
    raise EArgumentOutOfRangeException.Create('TWebSocketOptions.PongTimeout must be -1 or more');
  if Options.CloseTimeout < -1 then
    raise EArgumentOutOfRangeException.Create('TWebSocketOptions.CloseTimeout must be -1 or more');
  if Options.WriteTimeout < -1 then
    raise EArgumentOutOfRangeException.Create('TWebSocketOptions.WriteTimeout must be -1 or more');
end;

// The milliseconds since Start, a time stamp of TStopwatch (the program's clock).
function MillisecondsSince(Start: Int64): Int64;
begin
  Result := (TStopwatch.GetTimeStamp - Start) * 1000 div TStopwatch.Frequency;
end;

{ TWebSocketEnumerator }

function TWebSocketEnumerator.MoveNext: Boolean;
begin
  try
    FCurrent := FSocket.Receive;
    Result := True;
  except
    on E: EWebSocketClosed do
      Result := False;
  end;
end;

{ TWebSocket }

constructor TWebSocket.CreateClient(const Stream: TStream; OwnsStream: Boolean);
begin
  inherited Create;
  Init(Stream, TWebSocketOptions.Default, True, OwnsStream);
end;

constructor TWebSocket.CreateClient(
  const Stream: TStream;
  const Options: TWebSocketOptions;
  OwnsStream: Boolean
);
begin
  inherited Create;
  Init(Stream, Options, True, OwnsStream);
end;

constructor TWebSocket.CreateServer(const Stream: TStream; OwnsStream: Boolean);
begin
  inherited Create;
  Init(Stream, TWebSocketOptions.Default, False, OwnsStream);
end;

constructor TWebSocket.CreateServer(
  const Stream: TStream;
  const Options: TWebSocketOptions;
  OwnsStream: Boolean
);
begin
  inherited Create;
  Init(Stream, Options, False, OwnsStream);
end;

procedure TWebSocket.Init(
  const Stream: TStream;
  const Options: TWebSocketOptions;
  Client, OwnsStream: Boolean
);
begin
  if Stream = nil then
    raise EArgumentException.Create('TWebSocket: the stream is nil');
  CheckWebSocketOptions(Options);
  FStream := Stream;
  FOwnsStream := OwnsStream;
  FClient := Client;
  FOptions := Options;
  FState := TWebSocketState.Open;
  FSendLock := TMutex.Create;
  FResponseHeaders := THttpHeaders.Create;
  SetLength(FBuffer, ReadBufferSize);
  // Without a clock no time can be measured: the time limits do not apply.
  FTimed := TCapabilities.Clock;
end;

// A client over the connection of the host's WebSocket client (README.md 12). Of the time limits
// of the options, only CloseTimeout applies (the host does the pings and writes the frames).
constructor TWebSocket.CreateBrowser(
  const Connection: TWebSocketBrowserConnection;
  const Options: TWebSocketOptions
);
begin
  inherited Create;
  FBrowser := Connection;
  FClient := True;
  FOptions := Options;
  FState := TWebSocketState.Open;
  FSendLock := TMutex.Create;
  FResponseHeaders := THttpHeaders.Create;
  FTimed := TCapabilities.Clock;
end;

// Starts the buffer with Bytes, read from the stream ahead of the first frame.
procedure TWebSocket.TakeBytes(const Bytes: TBytes);
begin
  if Length(Bytes) > Length(FBuffer) then
    SetLength(FBuffer, Length(Bytes));
  BytesCopy(FBuffer, 0, Bytes, 0, Length(Bytes));
  FStart := 0;
  FStop := Length(Bytes);
end;

destructor TWebSocket.Destroy;
begin
  // No close frame: a destructor cannot wait for I/O (Close does the closing handshake).
  Finish;
  inherited Destroy;
end;

function TWebSocket.GetEnumerator: TWebSocketEnumerator;
begin
  Result := Default(TWebSocketEnumerator);
  Result.FSocket := Self;
end;

// Reads from the stream within Limit milliseconds (-1 for no limit). TimedOut tells whether the
// limit passed first, with nothing read. A time limit of the caller or of the stream that passes
// first raises its ETimeoutError.
function TWebSocket.TimedRead(
  var Buffer: TBytes;
  Offset, Count, Limit: Integer;
  out TimedOut: Boolean
): Integer;
begin
  TimedOut := False;
  if Limit = -1 then
    Exit(FStream.Read(Buffer, Offset, Count));
  var Start := TStopwatch.GetTimeStamp;
  var Stream := FStream;
  // An anonymous method cannot capture the var parameter itself.
  var Part := Buffer;
  try
    Result := TTask.WithTimeout<Integer>(
      Cardinal(Limit),
      function: Integer
      begin
        Result := Stream.Read(Part, Offset, Count);
      end
    );
  except
    on E: ETimeoutError do
    begin
      if MillisecondsSince(Start) < Limit then
        raise;
      TimedOut := True;
      Result := 0;
    end;
  end;
  Buffer := Part;
  // A time limit of the caller that passed at the same time wins.
  if TimedOut then
    TTask.CheckCanceled;
end;

// Reads from the stream for Receive and the closing handshake under the time limits of the
// options: after PingInterval with nothing received it sends a ping, and gives up PongTimeout
// later; once the close frame is sent, it gives up at CloseTimeout.
function TWebSocket.ReadStream(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := 0;
  while True do
  begin
    var Closing := FCloseSent;
    var Limit := -1;
    if not FTimed then
      Limit := -1
    else if Closing then
      Limit := CloseRemaining
    else if FPingSent then
      Limit := FOptions.PongTimeout
    else if FOptions.PingInterval > 0 then
      Limit := FOptions.PingInterval;
    var TimedOut: Boolean;
    try
      Result := TimedRead(Buffer, Offset, Count, Limit, TimedOut);
    except
      on E: Exception do
      begin
        // The watchdog of WatchClose closed the stream under this read.
        if FCloseTimedOut and ((E is ESocketError) or (E is EStreamError)) then
          CloseTimedOut;
        raise;
      end;
    end;
    if not TimedOut then
    begin
      // The watchdog of WatchClose ended the connection while this read waited (on a stream
      // that is not owned, so the read went on).
      if FCloseTimedOut then
        CloseTimedOut;
      if Result > 0 then
        FPingSent := False;
      Exit;
    end;
    if Closing then
      CloseTimedOut
    else if FCloseSent then
      // The close frame was sent while this read waited: wait the rest of CloseTimeout.
      Continue
    else if FPingSent then
    begin
      Abandon;
      raise EWebSocketError.Create(
        Format('no pong within %d ms', [FOptions.PongTimeout]),
        TWebSocketCloseCode.AbnormalClosure
      );
    end
    else
      SendKeepAlive;
  end;
end;

// The milliseconds left of CloseTimeout since the close frame was sent (-1 for no limit).
function TWebSocket.CloseRemaining: Integer;
begin
  if FOptions.CloseTimeout = -1 then
    Exit(-1);
  Result := Integer(Max(Int64(0), FOptions.CloseTimeout - MillisecondsSince(FCloseStart)));
end;

// Notes that the close frame is sent (or about to be): no frame may follow, and CloseTimeout
// counts from now.
procedure TWebSocket.MarkCloseSent;
begin
  FCloseSent := True;
  if FTimed then
    FCloseStart := TStopwatch.GetTimeStamp;
end;

// Sends the ping of PingInterval, unless the closing handshake began.
procedure TWebSocket.SendKeepAlive;
begin
  FSendLock.Acquire;
  try
    if FCloseSent or (FState <> TWebSocketState.Open) then
      Exit;
    WriteFrame(OpPing, nil);
    FPingSent := True;
  finally
    FSendLock.Release;
  end;
end;

// Ends the connection whose closing handshake outlasted CloseTimeout: without the peer's close
// frame as 1006; after it (a client waiting for the server to end the connection) with the code
// received.
procedure TWebSocket.EndCloseTimedOut;
begin
  FCloseTimedOut := True;
  if FCloseReceived then
    Finish
  else
    Abandon;
end;

procedure TWebSocket.CloseTimedOut;
begin
  EndCloseTimedOut;
  raise EWebSocketClosed.Create(
    Format('the peer did not answer the close frame within %d ms', [FOptions.CloseTimeout]),
    FCloseCode,
    FCloseReason
  );
end;

// After a close frame sent while another task receives: that task may wait in a read begun
// before it, so a detached task ends the connection at CloseTimeout (closing the stream wakes
// the read).
procedure TWebSocket.WatchClose;
begin
  if not FReceiving or not FTimed or (FOptions.CloseTimeout = -1) then
    Exit;
  var Ws := Self;
  var Wait := CloseRemaining;
  FWatchdog := TTask.Detached(
    procedure
    begin
      try
        Sleep(Wait);
      except
        on E: ECanceledError do
          Exit;
        on E: EInterrupted do
          Exit;
      end;
      Ws.FWatchdog := nil;
      if Ws.FState <> TWebSocketState.Closed then
        Ws.EndCloseTimedOut;
    end
  );
end;

// Reads from the stream until Count bytes are buffered; False if the stream ends first.
function TWebSocket.Fill(Count: Integer): Boolean;
begin
  while FStop - FStart < Count do
  begin
    if FStart > 0 then
    begin
      BytesCopy(FBuffer, 0, FBuffer, FStart, FStop - FStart);
      FStop := FStop - FStart;
      FStart := 0;
    end;
    var N := ReadStream(FBuffer, FStop, Length(FBuffer) - FStop);
    if N = 0 then
      Exit(False);
    FStop := FStop + N;
  end;
  Result := True;
end;

// Rejects the frame whose header is buffered, with a payload of Length bytes, if RFC 6455 5
// does not allow it here (docs/spec/stdlib/Puy.Net.WebSocket/README.md 4).
procedure TWebSocket.CheckHeader(Length: Int64);
begin
  if FBuffer[FStart] and $70 <> 0 then
    Fail(TWebSocketCloseCode.ProtocolError, 'the frame has reserved bits set');
  if not (FOpcode in [OpContinuation, OpText, OpBinary, OpClose, OpPing, OpPong]) then
    Fail(
      TWebSocketCloseCode.ProtocolError,
      Format('the frame has the unknown opcode %d', [FOpcode])
    );
  if FClient and FMasked then
    Fail(TWebSocketCloseCode.ProtocolError, 'the server sent a masked frame');
  if not FClient and not FMasked then
    Fail(TWebSocketCloseCode.ProtocolError, 'the client sent an unmasked frame');
  if FOpcode >= OpClose then
  begin
    if not FFin then
      Fail(TWebSocketCloseCode.ProtocolError, 'a control frame is fragmented');
    if Length > MaxControlPayload then
      Fail(TWebSocketCloseCode.ProtocolError, 'a control frame is longer than 125 bytes');
    Exit;
  end;
  if (FOpcode = OpContinuation) and not FInMessage then
    Fail(TWebSocketCloseCode.ProtocolError, 'a continuation frame has no message to continue');
  if (FOpcode <> OpContinuation) and FInMessage then
    Fail(
      TWebSocketCloseCode.ProtocolError,
      'a data frame started a message before the last one ended'
    );
  var Joined := 0;
  if FInMessage then
    Joined := FMessageLength;
  if Length > FOptions.MaxMessageSize - Joined then
    Fail(
      TWebSocketCloseCode.MessageTooBig,
      Format('the message is larger than %d bytes', [FOptions.MaxMessageSize])
    );
end;

// Checks Bytes[Checked..Count - 1], the part of a text message not checked yet, as UTF-8 and
// returns where the next check starts. A character cut at the end waits for the next fragment
// unless this is the last one; anything else invalid fails with 1007 at once, without waiting
// for the rest of the message.
function TWebSocket.CheckText(const Bytes: TBytes; Checked, Count: Integer; Last: Boolean): Integer;
begin
  var Whole := Puy.Net.WebSocket.Native.Utf8Prefix(Bytes, Checked, Count - Checked);
  if (Whole < 0) or (Last and (Checked + Whole < Count)) then
    Fail(TWebSocketCloseCode.InvalidPayload, 'the text message is not valid UTF-8');
  Result := Checked + Whole;
end;

// Reads one frame into FFin, FOpcode and FPayload (unmasked); False if the stream ends first.
// A canceled read keeps what it read: the next call goes on from there.
function TWebSocket.ReadFrame: Boolean;
begin
  if not FHaveHeader then
  begin
    if not Fill(2) then
      Exit(False);
    var B1 := FBuffer[FStart + 1];
    var Len7 := B1 and $7F;
    var Size := 2;
    if Len7 = 126 then
      Size := Size + 2
    else if Len7 = 127 then
      Size := Size + 8;
    if B1 and $80 <> 0 then
      Size := Size + 4;
    if not Fill(Size) then
      Exit(False);
    FFin := FBuffer[FStart] and $80 <> 0;
    FOpcode := FBuffer[FStart] and $0F;
    FMasked := B1 and $80 <> 0;
    var Length: Int64 := Len7;
    if Len7 = 126 then
      Length := FBuffer[FStart + 2] shl 8 or FBuffer[FStart + 3]
    else if Len7 = 127 then
    begin
      if FBuffer[FStart + 2] and $80 <> 0 then
        Fail(
          TWebSocketCloseCode.ProtocolError,
          'the frame length has its most significant bit set'
        );
      Length := 0;
      for var I := 2 to 9 do
        Length := Length shl 8 or FBuffer[FStart + I];
    end;
    CheckHeader(Length);
    if FMasked then
    begin
      SetLength(FMaskKey, 4);
      BytesCopy(FMaskKey, 0, FBuffer, FStart + Size - 4, 4);
    end;
    FStart := FStart + Size;
    FHaveHeader := True;
    FPayloadLength := Integer(Length);
    FPayloadRead := 0;
    FPayload := nil;
    SetLength(FPayload, FPayloadLength);
  end;
  while FPayloadRead < FPayloadLength do
  begin
    var Want := FPayloadLength - FPayloadRead;
    var N: Integer;
    if FStop > FStart then
    begin
      N := Min(Want, FStop - FStart);
      BytesCopy(FPayload, FPayloadRead, FBuffer, FStart, N);
      FStart := FStart + N;
    end
    else if Want >= ReadBufferSize then
    begin
      N := ReadStream(FPayload, FPayloadRead, Want);
      if N = 0 then
        Exit(False);
    end
    else
    begin
      FStart := 0;
      FStop := 0;
      if not Fill(1) then
        Exit(False);
      Continue;
    end;
    FPayloadRead := FPayloadRead + N;
  end;
  if FMasked then
    FPayload := Puy.Net.WebSocket.Native.Mask(nil, FPayload, FMaskKey);
  FHaveHeader := False;
  Result := True;
end;

// Handles the close frame in FPayload: answers it unless the close frame was sent, ends the
// connection and raises EWebSocketClosed.
procedure TWebSocket.ReceiveClose;
begin
  var Code: Word := TWebSocketCloseCode.NoStatusReceived;
  var Reason := '';
  if Length(FPayload) = 1 then
    Fail(TWebSocketCloseCode.ProtocolError, 'the close frame has a 1-byte payload');
  if Length(FPayload) >= 2 then
  begin
    Code := FPayload[0] shl 8 or FPayload[1];
    if not IsSendableCloseCode(Code) then
      Fail(
        TWebSocketCloseCode.ProtocolError,
        Format('the close frame has the invalid code %d', [Code])
      );
    if not IsValidUtf8(FPayload, 2, Length(FPayload) - 2) then
      Fail(TWebSocketCloseCode.InvalidPayload, 'the reason of the close frame is not valid UTF-8');
    Reason := TEncoding.UTF8.GetString(FPayload, 2, Length(FPayload) - 2);
  end;
  var ByPeer := False;
  try
    FSendLock.Acquire;
    try
      if not FCloseSent and (FState <> TWebSocketState.Closed) then
      begin
        ByPeer := True;
        MarkCloseSent;
        FState := TWebSocketState.Closing;
        var Answer: TBytes := nil;
        if Code <> TWebSocketCloseCode.NoStatusReceived then
          Answer := ClosePayload(Code, nil);
        try
          WriteFrame(OpClose, Answer);
        except
          on E: ESocketError do
          begin
          end;
          on E: EStreamError do
          begin
          end;
        end;
      end;
    finally
      FSendLock.Release;
    end;
  finally
    // The closing handshake is complete with the peer's close frame: its code stays even when
    // the answer could not be written (and the connection was abandoned).
    FCloseCode := Code;
    FCloseReason := Reason;
    FCloseReceived := True;
  end;
  try
    // The server ends the TCP connection first (RFC 6455 7.1.1): the client waits for it.
    if FClient then
      WaitForEnd;
  finally
    Finish;
  end;
  if ByPeer then
  begin
    var Msg := Format('the peer closed the WebSocket with code %d', [Code]);
    if Code = TWebSocketCloseCode.NoStatusReceived then
      Msg := 'the peer closed the WebSocket without a status code';
    raise EWebSocketClosed.Create(Msg, Code, Reason);
  end;
  raise EWebSocketClosed.Create('the WebSocket is closed', Code, Reason);
end;

// Reads until the stream ends, leaving what it reads.
procedure TWebSocket.WaitForEnd;
begin
  if FState = TWebSocketState.Closed then
    Exit;
  try
    FStart := 0;
    FStop := 0;
    while ReadStream(FBuffer, 0, Length(FBuffer)) > 0 do
    begin
    end;
  except
    on E: ESocketError do
    begin
    end;
    on E: EStreamError do
    begin
    end;
  end;
end;

// Reads frames until a message is whole: answers pings, and ends at the close frame.
function TWebSocket.ReceiveCore: TWebSocketMessage;
begin
  if FBrowser <> nil then
    Exit(BrowserReceive);
  Result := Default(TWebSocketMessage);
  while True do
  begin
    var Got: Boolean;
    try
      Got := ReadFrame;
    except
      // A failure of the stream ends the connection; a canceled read does not.
      on E: ESocketError do
      begin
        Abandon;
        raise;
      end;
    end;
    if not Got then
    begin
      Abandon;
      raise EWebSocketError.Create(
        'the connection closed without a closing handshake',
        TWebSocketCloseCode.AbnormalClosure
      );
    end;
    case FOpcode of
      OpPing:
      begin
        FSendLock.Acquire;
        try
          if not FCloseSent and (FState = TWebSocketState.Open) then
            WriteFrame(OpPong, FPayload);
        finally
          FSendLock.Release;
        end;
      end;
      OpPong:
      begin
      end;
      OpClose:
        ReceiveClose;
    else
      if FOpcode <> OpContinuation then
      begin
        if FOpcode = OpText then
          FMessageType := TWebSocketMessageType.Text
        else
          FMessageType := TWebSocketMessageType.Binary;
        if FFin then
        begin
          if FMessageType = TWebSocketMessageType.Text then
            CheckText(FPayload, 0, Length(FPayload), True);
          Result.MessageType := FMessageType;
          Result.Data := FPayload;
        end
        else
        begin
          FInMessage := True;
          FMessage := FPayload;
          FMessageLength := Length(FPayload);
          FChecked := 0;
          if FMessageType = TWebSocketMessageType.Text then
            FChecked := CheckText(FMessage, 0, FMessageLength, False);
        end;
      end
      else
      begin
        var Count := Length(FPayload);
        if FMessageLength + Count > Length(FMessage) then
          SetLength(
            FMessage,
            Integer(
              Max(
                Int64(FMessageLength + Count),
                Min(Int64(Length(FMessage)) * 2, Int64(FOptions.MaxMessageSize))
              )
            )
          );
        if Count > 0 then
          BytesCopy(FMessage, FMessageLength, FPayload, 0, Count);
        FMessageLength := FMessageLength + Count;
        if FMessageType = TWebSocketMessageType.Text then
          FChecked := CheckText(FMessage, FChecked, FMessageLength, FFin);
        if FFin then
        begin
          SetLength(FMessage, FMessageLength);
          Result.MessageType := FMessageType;
          Result.Data := FMessage;
          FInMessage := False;
          FMessage := nil;
          FMessageLength := 0;
        end;
      end;
      FPayload := nil;
      if FFin then
        Exit;
    end;
  end;
end;

function TWebSocket.Receive: TWebSocketMessage;
begin
  if FReceiving then
    raise EInvalidOperation.Create('TWebSocket.Receive: another task is already receiving');
  if FState = TWebSocketState.Closed then
    RaiseClosed;
  FReceiving := True;
  try
    Result := ReceiveCore;
  finally
    FReceiving := False;
  end;
end;

// The next message of the host's WebSocket client, or the end of the connection as ReceiveClose
// and ReceiveCore end it (README.md 12): the host checked the frames and answered the close
// frame.
function TWebSocket.BrowserReceive: TWebSocketMessage;
var
  Event: TWebSocketBrowserEvent;
begin
  Result := Default(TWebSocketMessage);
  Event := Default(TWebSocketBrowserEvent);
  // After the close frame, the peer's comes within CloseTimeout (README.md 5), else the
  // connection ends
  if FCloseSent and FTimed and (FOptions.CloseTimeout <> -1) then
  begin
    var Connection := FBrowser;
    try
      Event := TTask.WithTimeout<TWebSocketBrowserEvent>(
        Cardinal(CloseRemaining),
        function: TWebSocketBrowserEvent
        begin
          Result := Connection.Receive;
        end
      );
    except
      // A time limit of the caller that passed first is its own
      on E: ETimeoutError do
        if CloseRemaining = 0 then
          CloseTimedOut
        else
          raise;
    end;
  end
  else
    Event := FBrowser.Receive;
  // The watchdog of WatchClose ended the connection while this task waited
  if FCloseTimedOut then
    raise EWebSocketClosed.Create(
      Format('the peer did not answer the close frame within %d ms', [FOptions.CloseTimeout]),
      FCloseCode,
      FCloseReason
    );
  case Event.Kind of
    0, 1:
    begin
      if Event.Kind = 0 then
        Result.MessageType := TWebSocketMessageType.Text
      else
        Result.MessageType := TWebSocketMessageType.Binary;
      Result.Data := Event.Data;
    end;
    3:
    begin
      // The host closed the connection (without the code 1009, which a browser cannot send)
      Abandon;
      raise EWebSocketError.Create(
        Format(
          'the message of %d bytes is larger than %d bytes',
          [Event.Size, FOptions.MaxMessageSize]
        ),
        TWebSocketCloseCode.MessageTooBig
      );
    end;
  else
    if not Event.Clean then
    begin
      Abandon;
      raise EWebSocketError.Create(
        'the connection closed without a closing handshake',
        TWebSocketCloseCode.AbnormalClosure
      );
    end;
    var Code := Word(Event.Code);
    var ByPeer := not FCloseSent;
    FCloseSent := True;
    FCloseCode := Code;
    FCloseReason := Event.Reason;
    FCloseReceived := True;
    Finish;
    if ByPeer then
    begin
      var Msg := Format('the peer closed the WebSocket with code %d', [Code]);
      if Code = TWebSocketCloseCode.NoStatusReceived then
        Msg := 'the peer closed the WebSocket without a status code';
      raise EWebSocketClosed.Create(Msg, Code, FCloseReason);
    end;
    raise EWebSocketClosed.Create('the WebSocket is closed', Code, FCloseReason);
  end;
end;

// Writes one unfragmented frame, masked by a client; the caller holds FSendLock. A write that
// fails or is canceled may have left part of the frame: the connection is abandoned.
procedure TWebSocket.WriteFrame(Opcode: Integer; const Payload: TBytes);
begin
  if FBrowser <> nil then
  begin
    BrowserWrite(Opcode, Payload);
    Exit;
  end;
  var Count := Length(Payload);
  var Size := 2;
  if Count > 65535 then
    Size := Size + 8
  else if Count > MaxControlPayload then
    Size := Size + 2;
  var MaskBit := 0;
  if FClient then
  begin
    Size := Size + 4;
    MaskBit := $80;
  end;
  // The header; a client's frame is the header with the masked payload (Puy.Net.WebSocket.Native)
  var Frame: TBytes;
  if FClient then
    SetLength(Frame, Size)
  else
    SetLength(Frame, Size + Count);
  Frame[0] := Byte($80 or Opcode);
  if Count <= MaxControlPayload then
    Frame[1] := Byte(MaskBit or Count)
  else if Count <= 65535 then
  begin
    Frame[1] := Byte(MaskBit or 126);
    Frame[2] := Byte(Count shr 8);
    Frame[3] := Byte(Count and $FF);
  end
  else
  begin
    Frame[1] := Byte(MaskBit or 127);
    var Length64: Int64 := Count;
    for var I := 0 to 7 do
      Frame[2 + I] := Byte((Length64 shr (8 * (7 - I))) and $FF);
  end;
  if FClient then
  begin
    var Key := TCryptoRandom.Bytes(4);
    BytesCopy(Frame, Size - 4, Key, 0, 4);
    Frame := Puy.Net.WebSocket.Native.Mask(Frame, Payload, Key);
  end
  else if Count > 0 then
    BytesCopy(Frame, Size, Payload, 0, Count);
  try
    if FTimed and (FOptions.WriteTimeout <> -1) then
    begin
      var Stream := FStream;
      TTask.WithTimeout(
        Cardinal(FOptions.WriteTimeout),
        procedure
        begin
          Stream.WriteBuffer(Frame, Length(Frame));
        end
      );
    end
    else
      FStream.WriteBuffer(Frame, Length(Frame));
  except
    Abandon;
    raise;
  end;
end;

// What WriteFrame writes, given to the host's WebSocket client: a message, or the start of the
// closing handshake (a code the browser cannot send goes as a close frame without a code).
procedure TWebSocket.BrowserWrite(Opcode: Integer; const Payload: TBytes);
begin
  if Opcode = OpClose then
  begin
    var Code := 0;
    var Reason := '';
    if Length(Payload) >= 2 then
    begin
      Code := Payload[0] shl 8 or Payload[1];
      Reason := TEncoding.UTF8.GetString(Payload, 2, Length(Payload) - 2);
    end;
    FBrowser.Close(Code, Reason);
  end
  else if not FBrowser.Send(Payload, Opcode = OpText) then
    // The peer's close frame came and is not received yet
    raise EWebSocketClosed.Create('the WebSocket is closing', FCloseCode, FCloseReason);
end;

procedure TWebSocket.Send(Opcode: Integer; const Payload: TBytes);
begin
  FSendLock.Acquire;
  try
    if FCloseSent or (FState = TWebSocketState.Closed) then
      RaiseClosed;
    WriteFrame(Opcode, Payload);
  finally
    FSendLock.Release;
  end;
end;

procedure TWebSocket.SendText(const S: string);
begin
  Send(OpText, TEncoding.UTF8.GetBytes(S));
end;

procedure TWebSocket.SendBinary(const Data: TBytes);
begin
  Send(OpBinary, Data);
end;

// A browser has no way to send a ping (it answers the server's pings itself).
procedure CheckPingable(const Browser: TWebSocketBrowserConnection);
begin
  if Browser <> nil then
    raise ENotSupportedException.Create('TWebSocket.Ping: the browser cannot send a ping');
end;

procedure TWebSocket.Ping;
begin
  CheckPingable(FBrowser);
  Send(OpPing, nil);
end;

procedure TWebSocket.Ping(const Data: TBytes);
begin
  CheckPingable(FBrowser);
  if Length(Data) > MaxControlPayload then
    raise EArgumentException.Create('TWebSocket.Ping: the data must be at most 125 bytes');
  Send(OpPing, Data);
end;

procedure TWebSocket.Close(Code: Word; const Reason: string);
begin
  if not IsSendableCloseCode(Code) then
    raise EArgumentOutOfRangeException.Create(
      Format('TWebSocket.Close: the code %d cannot be sent', [Code])
    );
  if (FBrowser <> nil) and (Code <> TWebSocketCloseCode.NormalClosure) and
      ((Code < 3000) or (Code > 4999)) then
    raise ENotSupportedException.Create(
      Format(
        'TWebSocket.Close: the browser cannot send the code %d (only 1000 and 3000-4999)',
        [Code]
      )
    );
  var ReasonBytes := TEncoding.UTF8.GetBytes(Reason);
  if Length(ReasonBytes) > MaxControlPayload - 2 then
    raise EArgumentException.Create(
      'TWebSocket.Close: the reason must be at most 123 bytes in UTF-8'
    );
  if SendClose(Code, ReasonBytes) then
  begin
    WatchClose;
    AwaitClose;
  end;
end;

// Sends a close frame and makes the state Closing, unless a close frame was sent or the
// connection ended; returns whether it sent one. A failed write ends the connection (WriteFrame)
// without an exception: the closing handshake cannot go on either way.
function TWebSocket.SendClose(Code: Word; const Reason: TBytes): Boolean;
begin
  FSendLock.Acquire;
  try
    if FCloseSent or (FState = TWebSocketState.Closed) then
      Exit(False);
    MarkCloseSent;
    FState := TWebSocketState.Closing;
    try
      WriteFrame(OpClose, ClosePayload(Code, Reason));
    except
      on E: ESocketError do
      begin
      end;
      on E: EStreamError do
      begin
      end;
    end;
    Result := True;
  finally
    FSendLock.Release;
  end;
end;

// Waits for the peer's close frame, unless a task is receiving (it meets the frame), leaving the
// messages that come before it.
procedure TWebSocket.AwaitClose;
begin
  if (FState = TWebSocketState.Closed) or FReceiving then
    Exit;
  FReceiving := True;
  try
    try
      while True do
        ReceiveCore;
    except
      on E: EWebSocketClosed do
      begin
      end;
      on E: ESocketError do
      begin
      end;
      on E: EStreamError do
        Abandon;
    end;
  finally
    FReceiving := False;
  end;
end;

// Starts the closing handshake with 1001 (Going Away) for a server that shuts down, without
// waiting for the peer's answer: the task that receives, or EndAccepted, waits for it.
procedure TWebSocket.GoAway;
begin
  if SendClose(TWebSocketCloseCode.GoingAway, nil) then
    WatchClose;
end;

// Ends the connection of Accept when its procedure returns: closes with Code if it is open, and
// waits for the peer's close frame if a close frame was sent.
procedure TWebSocket.EndAccepted(Code: Word);
begin
  if FState = TWebSocketState.Open then
    Close(Code)
  else if FState = TWebSocketState.Closing then
    AwaitClose;
end;

// Sends a close frame with Code (unless one was sent) and ends the connection: the peer sent
// what this end does not take.
procedure TWebSocket.Refuse(Code: Word);
begin
  FSendLock.Acquire;
  try
    if not FCloseSent and (FState <> TWebSocketState.Closed) then
    begin
      MarkCloseSent;
      try
        WriteFrame(OpClose, ClosePayload(Code, nil));
      except
        on E: ESocketError do
        begin
        end;
        on E: EStreamError do
        begin
        end;
      end;
    end;
  finally
    FSendLock.Release;
  end;
  Abandon;
end;

// Refuses with Code and raises EWebSocketError: the peer broke the protocol or a limit.
procedure TWebSocket.Fail(Code: Word; const Msg: string);
begin
  Refuse(Code);
  raise EWebSocketError.Create(Msg, Code);
end;

// Ends the connection without a closing handshake from the peer.
procedure TWebSocket.Abandon;
begin
  if FState = TWebSocketState.Closed then
    Exit;
  FCloseCode := TWebSocketCloseCode.AbnormalClosure;
  Finish;
end;

// Marks the connection closed and closes the stream if it is owned.
procedure TWebSocket.Finish;
begin
  if FState = TWebSocketState.Closed then
    Exit;
  FState := TWebSocketState.Closed;
  if FWatchdog <> nil then
  begin
    var Watchdog := FWatchdog;
    FWatchdog := nil;
    Watchdog.Cancel;
  end;
  if FBrowser <> nil then
    FBrowser.Abort
  else if FOwnsStream then
    try
      FStream.Close;
    except
      on E: ESocketError do
      begin
      end;
      on E: EStreamError do
      begin
      end;
    end;
end;

procedure TWebSocket.RaiseClosed;
begin
  if FState = TWebSocketState.Closed then
    raise EWebSocketClosed.Create('the WebSocket is closed', FCloseCode, FCloseReason);
  raise EWebSocketClosed.Create('the WebSocket is closing', FCloseCode, FCloseReason);
end;

{ IMessageConnection (docs/spec/stdlib/Puy.Net.WebSocket/README.md 8) }

const
  EndSentText = 'the sending side of the WebSocket is closed';

procedure TWebSocket.SendMessage(const Data: TBytes);
begin
  // As TMessageStream: a message the peer would refuse with the same settings is not sent.
  if Length(Data) > FOptions.MaxMessageSize then
    raise EArgumentException.Create(
      Format(
        'TWebSocket.SendMessage: the message is %d bytes, more than MaxMessageSize (%d)',
        [Length(Data), FOptions.MaxMessageSize]
      )
    );
  FSendLock.Acquire;
  try
    if FCloseSent or (FState = TWebSocketState.Closed) then
      RaiseClosed;
    if FEndSent then
      raise EMessageStreamError.Create(EndSentText);
    WriteFrame(OpBinary, Data);
  finally
    FSendLock.Release;
  end;
end;

// The end of messages is an empty text message: the WebSocket stays open, so that the peer can
// go on sending (the closing handshake would end both directions).
procedure TWebSocket.CloseSend;
begin
  FSendLock.Acquire;
  try
    if FCloseSent or (FState = TWebSocketState.Closed) then
      RaiseClosed;
    if FEndSent then
      raise EMessageStreamError.Create(EndSentText);
    FEndSent := True;
    WriteFrame(OpText, nil);
  finally
    FSendLock.Release;
  end;
end;

function TWebSocket.ReceiveMessage(out Data: TBytes): Boolean;
begin
  Data := nil;
  if FEndReceived then
    Exit(False);
  var Msg := Receive;
  if Msg.MessageType = TWebSocketMessageType.Text then
  begin
    if Length(Msg.Data) = 0 then
    begin
      FEndReceived := True;
      Exit(False);
    end;
    Refuse(TWebSocketCloseCode.UnsupportedData);
    raise EMessageStreamError.Create(
      'the WebSocket received a text message; the messages of a connection are binary'
    );
  end;
  Data := Msg.Data;
  Result := True;
end;

// IMessageConnection.Close: the end of messages (unless sent), then the closing handshake.
procedure TWebSocket.CloseConnection;
begin
  FSendLock.Acquire;
  try
    if not FEndSent and not FCloseSent and (FState = TWebSocketState.Open) then
    begin
      FEndSent := True;
      try
        WriteFrame(OpText, nil);
      except
        on E: ESocketError do
        begin
        end;
        on E: EStreamError do
        begin
        end;
      end;
    end;
  finally
    FSendLock.Release;
  end;
  Close(TWebSocketCloseCode.NormalClosure);
end;

{ The client's opening handshake (RFC 6455 4.1) }

const
  // The GUID the server joins to the key in Sec-WebSocket-Accept (RFC 6455 1.3)
  AcceptGuid = '258EAFA5-E914-47DA-95CA-C5AB0DC85B11';

// The value of Sec-WebSocket-Accept for Key.
function AcceptValue(const Key: string): string;
begin
  Result := TNetEncoding.Base64.EncodeBytesToString(
    THashSHA1.GetHashBytes(Key + AcceptGuid)
  );
end;

function DefaultWebSocketPort(const Scheme: string): Integer;
begin
  if Scheme = 'wss' then
    Result := 443
  else
    Result := 80;
end;

// Reads Url as the target of a client: ws:// or wss://, a host, no fragment.
function WebSocketTarget(const Caller, Url: string): TURI;
begin
  Result := TURI.Create(Url);
  if (Result.Scheme <> 'ws') and (Result.Scheme <> 'wss') then
    raise EArgumentException.Create(
      Caller + ': the URL scheme `' + Result.Scheme +
          '` is not supported; the URL must be ws:// or wss://'
    );
  if Result.Host = '' then
    raise EArgumentException.Create(Caller + ': the URL `' + Url + '` has no host');
  if Pos('#', Url) > 0 then
    raise EArgumentException.Create(Caller + ': the URL `' + Url + '` has a fragment');
  if Result.Port = -1 then
    Result.Port := DefaultWebSocketPort(Result.Scheme);
end;

// Whether the handshake writes the header Name itself.
function IsHandshakeHeader(const Name: string): Boolean;
begin
  Result := SameText(Name, 'Host') or SameText(Name, 'Upgrade') or
      SameText(Name, 'Connection') or SameText(Copy(Name, 1, 14), 'Sec-WebSocket-');
end;

// Whether Name is a subprotocol of the ticket: the mark, or a ticket after the prefix.
function IsTicketSubprotocol(const Name: string): Boolean;
begin
  Result := (Name = TicketMark) or Name.StartsWith(TicketSubprotocolPrefix);
end;

// Whether a ticket a client sends is letters, digits, '-', '_' and '.' only.
function IsTicketText(const Ticket: string): Boolean;
begin
  for var C in Ticket do
    if not (C in ['A'..'Z', 'a'..'z', '0'..'9', '-', '_', '.']) then
      Exit(False);
  Result := True;
end;

// Whether the query of a URL has the parameter Name (names percent-decoded, + as a space).
function QueryHasParameter(const Query, Name: string): Boolean;
begin
  for var Pair in Query.Split(['&']) do
  begin
    var RawName := Pair;
    var Equals := Pos('=', Pair);
    if Equals > 0 then
      RawName := Copy(Pair, 1, Equals - 1);
    try
      if TURI.URLDecode(RawName, True) = Name then
        Exit(True);
    except
      on EArgumentException do
        Continue;
    end;
  end;
  Result := False;
end;

// The subprotocols a client offers: its own, then the ticket and the mark when the ticket goes
// in Sec-WebSocket-Protocol.
function OfferedSubprotocols(const Options: TWebSocketClientOptions): TArray<string>;
begin
  Result := Options.Subprotocols;
  if (Options.Ticket <> '') and
      (Options.TicketPlacement = TWebSocketTicketPlacement.Subprotocol) then
    Result := Result + [TicketSubprotocolPrefix + Options.Ticket, TicketMark];
end;

// The subprotocol an end shows for the one chosen: none for the mark of the ticket.
function VisibleSubprotocol(const Chosen: string): string;
begin
  if IsTicketSubprotocol(Chosen) then
    Result := ''
  else
    Result := Chosen;
end;

// Checks the options of Connect (and the URL Target) before any connection is made.
procedure CheckClientOptions(const Options: TWebSocketClientOptions; const Target: TURI);
begin
  if Options.HandshakeTimeout < -1 then
    raise EArgumentOutOfRangeException.Create(
      'TWebSocketClientOptions.HandshakeTimeout must be -1 or more'
    );
  CheckWebSocketOptions(Options.WebSocket);
  // The reader checks the limits with the messages of THttpLimits.
  THttpReader.Create(nil, Options.Limits);
  if Options.Headers <> nil then
    for var Header in Options.Headers do
      if SameText(Header.Name, 'Origin') then
        raise EArgumentException.Create(
          'TWebSocketClientOptions.Headers: set the header `Origin` with ' +
              'TWebSocketClientOptions.Origin'
        )
      else if IsHandshakeHeader(Header.Name) then
        raise EArgumentException.Create(
          'TWebSocketClientOptions.Headers: the header `' + Header.Name +
              '` is written by the handshake'
        );
  for var I := 0 to Length(Options.Subprotocols) - 1 do
  begin
    var Name := Options.Subprotocols[I];
    if not IsHttpToken(Name) then
      raise EArgumentException.Create(
        'TWebSocketClientOptions.Subprotocols: `' + Name + '` is not a valid subprotocol name'
      );
    for var J := 0 to I - 1 do
      if Options.Subprotocols[J] = Name then
        raise EArgumentException.Create(
          'TWebSocketClientOptions.Subprotocols: `' + Name + '` is offered twice'
        );
    if IsTicketSubprotocol(Name) then
      raise EArgumentException.Create(
        'TWebSocketClientOptions.Subprotocols: `' + Name + '` is reserved for the ticket'
      );
  end;
  if Options.Ticket = '' then
    Exit;
  if not IsTicketText(Options.Ticket) then
    raise EArgumentException.Create(
      'TWebSocketClientOptions.Ticket: the ticket must be letters, digits, ''-'', ''_'' and ' +
          '''.'' only'
    );
  if (Options.TicketPlacement = TWebSocketTicketPlacement.Query) and
      QueryHasParameter(Target.Query, 'ticket') then
    raise EArgumentException.Create(
      'TWebSocketClientOptions.Ticket: the URL already has the query parameter `ticket`'
    );
end;

// The request of the opening handshake.
function HandshakeRequest(
  const Target: TURI;
  const Key: string;
  const Options: TWebSocketClientOptions
): THttpRequestHead;
begin
  Result := THttpRequestHead.Create;
  Result.Target := Target.Path;
  if Result.Target = '' then
    Result.Target := '/';
  var Query := Target.Query;
  if (Options.Ticket <> '') and (Options.TicketPlacement = TWebSocketTicketPlacement.Query) then
  begin
    if Query <> '' then
      Query := Query + '&';
    Query := Query + 'ticket=' + Options.Ticket;
  end;
  if Query <> '' then
    Result.Target := Result.Target + '?' + Query;
  var Headers := Result.Headers;
  var Host := HttpHostText(Target.Host);
  if Target.Port <> DefaultWebSocketPort(Target.Scheme) then
    Host := Host + ':' + IntToStr(Target.Port);
  Headers.Add('Host', Host);
  Headers.Add('Upgrade', 'websocket');
  Headers.Add('Connection', 'Upgrade');
  Headers.Add('Sec-WebSocket-Key', Key);
  Headers.Add('Sec-WebSocket-Version', '13');
  var Offered := OfferedSubprotocols(Options);
  if Length(Offered) > 0 then
    Headers.Add('Sec-WebSocket-Protocol', string.Join(', ', Offered));
  if Options.Origin <> '' then
    Headers.Add('Origin', Options.Origin);
  // Proxy-Authorization is for the proxy only (on CONNECT), never for the server.
  if Options.Headers <> nil then
    for var Header in Options.Headers do
      if not SameText(Header.Name, 'Proxy-Authorization') then
        Headers.Add(Header.Name, Header.Value);
  // A header of the caller wins over the user name and password of the URL.
  if ((Target.UserName <> '') or (Target.Password <> '')) and
      not Headers.Contains('Authorization') then
    Headers.Add('Authorization', HttpBasicCredentials(Target));
end;

function ContainsText(const Items: TArray<string>; const Text: string): Boolean;
begin
  for var Item in Items do
    if SameText(Item, Text) then
      Exit(True);
  Result := False;
end;

// Checks the server's answer to the handshake (RFC 6455 4.1); returns the subprotocol chosen.
function CheckAnswer(
  const Answer: THttpResponseHead;
  const Key: string;
  const Offered: TArray<string>
): string;
begin
  if Answer = nil then
    raise EWebSocketHandshakeError.Create(
      'the server closed the connection before answering the handshake',
      0,
      nil
    );
  var Headers := Answer.Headers;
  if Answer.StatusCode <> THttpStatus.SwitchingProtocols then
  begin
    var Status := IntToStr(Answer.StatusCode);
    if Answer.ReasonPhrase <> '' then
      Status := Status + ' ' + Answer.ReasonPhrase;
    raise EWebSocketHandshakeError.Create(
      'the server answered the handshake with ' + Status,
      Answer.StatusCode,
      Headers
    );
  end;
  if not ContainsText(Headers.ListItems('Upgrade'), 'websocket') then
    raise EWebSocketHandshakeError.Create(
      'the answer to the handshake has no Upgrade: websocket',
      Answer.StatusCode,
      Headers
    );
  if not ContainsText(Headers.ListItems('Connection'), 'upgrade') then
    raise EWebSocketHandshakeError.Create(
      'the answer to the handshake has no Connection: upgrade',
      Answer.StatusCode,
      Headers
    );
  var Accepts := Headers.Values('Sec-WebSocket-Accept');
  if Length(Accepts) = 0 then
    raise EWebSocketHandshakeError.Create(
      'the answer to the handshake has no Sec-WebSocket-Accept',
      Answer.StatusCode,
      Headers
    );
  if (Length(Accepts) > 1) or (Accepts[0] <> AcceptValue(Key)) then
    raise EWebSocketHandshakeError.Create(
      'the Sec-WebSocket-Accept of the answer does not match the key',
      Answer.StatusCode,
      Headers
    );
  if Headers.Contains('Sec-WebSocket-Extensions') then
    raise EWebSocketHandshakeError.Create(
      'the server answered with the extension `' + Headers.Value('Sec-WebSocket-Extensions') +
          '`, which was not offered',
      Answer.StatusCode,
      Headers
    );
  var Chosen := Headers.Values('Sec-WebSocket-Protocol');
  if Length(Chosen) = 0 then
    Exit('');
  if Length(Chosen) > 1 then
    raise EWebSocketHandshakeError.Create(
      'the answer to the handshake has more than one Sec-WebSocket-Protocol',
      Answer.StatusCode,
      Headers
    );
  Result := Chosen[0];
  for var Name in Offered do
    if Name = Result then
      Exit;
  raise EWebSocketHandshakeError.Create(
    'the server chose the subprotocol `' + Result + '`, which was not offered',
    Answer.StatusCode,
    Headers
  );
end;

// Makes the client's opening handshake for Target over Stream (connected, with TLS for wss://),
// and the client end over it. The caller closes Stream on an exception.
class function TWebSocket.ClientHandshake(
  const Stream: TStream;
  const Target: TURI;
  const Options: TWebSocketClientOptions
): TWebSocket;
begin
  var Key := TNetEncoding.Base64.EncodeBytesToString(TCryptoRandom.Bytes(16));
  THttpWriter.Create(Stream).WriteRequestHead(HandshakeRequest(Target, Key, Options), 0).Close;
  var Reader := THttpReader.Create(Stream, Options.Limits);
  var Answer := Reader.ReadResponseHead;
  var Subprotocol := CheckAnswer(Answer, Key, OfferedSubprotocols(Options));
  Result := TWebSocket.CreateClient(Stream, Options.WebSocket);
  Result.FSubprotocol := VisibleSubprotocol(Subprotocol);
  Result.FResponseHeaders := Answer.Headers;
  // The first frames may have come with the head of the answer.
  Result.TakeBytes(Reader.TakeBuffered);
end;

// Connects to Target (through the proxy ProxyUrl unless it is ''), adds TLS for wss:// and
// makes the opening handshake.
class function TWebSocket.Handshake(
  const Target: TURI;
  const ProxyUrl: string;
  const Options: TWebSocketClientOptions
): TWebSocket;
begin
  var Stream: TIOStream;
  if ProxyUrl <> '' then
  begin
    // CONNECT carries the caller's User-Agent and Proxy-Authorization.
    var Given := THttpHeaders.Create;
    if Options.Headers <> nil then
      for var Header in Options.Headers do
        if SameText(Header.Name, 'User-Agent') or SameText(Header.Name, 'Proxy-Authorization') then
          Given.Add(Header.Name, Header.Value);
    var Dialer := THttpProxyDialer.Create(ProxyUrl, Target.Host, Target.Port, Given);
    Dialer.Limits := Options.Limits;
    Stream := Dialer.Dial;
  end
  else
    Stream := TTcpClient.Connect(Target.Host, Target.Port);
  try
    if Target.Scheme = 'wss' then
    begin
      var Tls := Options.Tls;
      if Tls.ServerName = '' then
        Tls.ServerName := Target.Host;
      Tls.Alpn := ['http/1.1'];
      var Secure := TTlsStream.Create(Stream, Tls);
      Stream := Secure;
      Secure.Handshake;
    end;
    Result := ClientHandshake(Stream, Target, Options);
  except
    Stream.Close;
    raise;
  end;
end;

// Whether Tls is Default(TTlsClientOptions). Every field of TTlsClientOptions is compared: a
// field added to it must be added here.
function IsDefaultTls(const Tls: TTlsClientOptions): Boolean;
begin
  Result := (Tls.ServerName = '') and (Tls.Trust = nil) and (Tls.ClientCertificatePem = '') and
      (Tls.ClientPrivateKeyPem = '') and (Length(Tls.Alpn) = 0) and
      (Tls.MinVersion = TTlsVersion.Tls12) and not Tls.DangerousAcceptAnyCertificate;
end;

// Refuses the settings that would change what a browser sends (README.md 12; design
// websocket.md 3.12). Direct: Connect, whose Tls and Proxy apply (a dialer's do not).
procedure CheckBrowserOptions(
  const Caller, Url: string;
  const Target: TURI;
  const Options: TWebSocketClientOptions;
  Direct: Boolean
);
begin
  if (Options.Headers <> nil) and (Options.Headers.Count > 0) then
    raise ENotSupportedException.Create(
      Caller + ': the browser cannot send TWebSocketClientOptions.Headers'
    );
  if Options.Origin <> '' then
    raise ENotSupportedException.Create(
      Caller + ': the browser cannot send TWebSocketClientOptions.Origin (it sends the page''s)'
    );
  if (Target.UserName <> '') or (Target.Password <> '') then
    raise ENotSupportedException.Create(
      Caller + ': the browser cannot send the user name and password of the URL'
    );
  if not Direct then
    Exit;
  if not IsDefaultTls(Options.Tls) then
    raise ENotSupportedException.Create(
      Caller + ': the browser cannot use TWebSocketClientOptions.Tls (it makes TLS itself)'
    );
  if Options.Proxy.ProxyFor(Url) <> '' then
    raise ENotSupportedException.Create(
      Caller + ': the browser cannot use TWebSocketClientOptions.Proxy (it uses its own)'
    );
end;

// Connects with the host's WebSocket client (README.md 12): the URL with the ticket of Query,
// the subprotocols with those of the ticket, and HandshakeTimeout around the whole.
class function TWebSocket.ConnectBrowser(
  const Url: string;
  const Target: TURI;
  const Options: TWebSocketClientOptions
): TWebSocket;
begin
  var Address := Url;
  if (Options.Ticket <> '') and (Options.TicketPlacement = TWebSocketTicketPlacement.Query) then
  begin
    if Target.Query <> '' then
      Address := Address + '&'
    else
      Address := Address + '?';
    Address := Address + 'ticket=' + Options.Ticket;
  end;
  var Offered := OfferedSubprotocols(Options);
  var MaxSize := Options.WebSocket.MaxMessageSize;
  var Connection: TWebSocketBrowserConnection;
  if Options.HandshakeTimeout = -1 then
    Connection := Puy.Net.WebSocket.Native.BrowserConnect(Address, Offered, MaxSize)
  else
    Connection := TTask.WithTimeout<TWebSocketBrowserConnection>(
      Cardinal(Options.HandshakeTimeout),
      function: TWebSocketBrowserConnection
      begin
        Result := Puy.Net.WebSocket.Native.BrowserConnect(Address, Offered, MaxSize);
      end
    );
  if Connection = nil then
    raise EWebSocketHandshakeError.Create(
      'the WebSocket connection to `' + Url + '` failed (the browser does not tell why)',
      0,
      nil
    );
  Result := TWebSocket.CreateBrowser(Connection, Options.WebSocket);
  Result.FSubprotocol := VisibleSubprotocol(Connection.Protocol);
end;

class function TWebSocket.Connect(const Url: string): TWebSocket;
begin
  Result := Connect(Url, TWebSocketClientOptions.Default);
end;

class function TWebSocket.Connect(
  const Url: string;
  const Options: TWebSocketClientOptions
): TWebSocket;
begin
  var Target := WebSocketTarget('TWebSocket.Connect', Url);
  CheckClientOptions(Options, Target);
  if Puy.Net.WebSocket.Native.BrowserAvailable(Url) then
  begin
    CheckBrowserOptions('TWebSocket.Connect', Url, Target, Options, True);
    Exit(ConnectBrowser(Url, Target, Options));
  end;
  var ProxyUrl := Options.Proxy.ProxyFor(Url);
  if Options.HandshakeTimeout = -1 then
    Exit(Handshake(Target, ProxyUrl, Options));
  Result := TTask.WithTimeout<TWebSocket>(
    Cardinal(Options.HandshakeTimeout),
    function: TWebSocket
    begin
      Result := Handshake(Target, ProxyUrl, Options);
    end
  );
end;

{ The server's opening handshake (RFC 6455 4.2) }

const
  // The status that asks for another version of the protocol (RFC 9110 15.5.22)
  UpgradeRequired = 426;

// Whether Key is 16 bytes in Base64 (RFC 6455 4.2.1): 24 characters, the last two '='.
function IsWebSocketKey(const Key: string): Boolean;
begin
  if (Length(Key) <> 24) or (Key[23] <> '=') or (Key[24] <> '=') then
    Exit(False);
  for var I := 1 to 22 do
    if not (Key[I] in ['A'..'Z', 'a'..'z', '0'..'9', '+', '/']) then
      Exit(False);
  // The last character holds 2 bits of the 16th byte and 4 unused ones, which must be 0
  Result := Key[22] in ['A', 'Q', 'g', 'w'];
end;

type
  // Why a request is not a WebSocket opening handshake ('' if it is), and the status to refuse
  // it with.
  THandshakeRefusal = record
    Text: string;
    Status: Integer;
  end;

function Refusal(Status: Integer; const Text: string): THandshakeRefusal;
begin
  Result := Default(THandshakeRefusal);
  Result.Status := Status;
  Result.Text := Text;
end;

function HandshakeRefusal(
  const Method: string;
  Version: THttpVersion;
  const Headers: THttpHeaders
): THandshakeRefusal;
begin
  if Method <> 'GET' then
    Exit(Refusal(THttpStatus.BadRequest, 'the WebSocket handshake must be a GET request'));
  if Version <> THttpVersion.Http11 then
    Exit(Refusal(THttpStatus.BadRequest, 'the WebSocket handshake must be an HTTP/1.1 request'));
  if not ContainsText(Headers.ListItems('Upgrade'), 'websocket') then
    Exit(Refusal(THttpStatus.BadRequest, 'the request has no Upgrade: websocket'));
  if not ContainsText(Headers.ListItems('Connection'), 'upgrade') then
    Exit(Refusal(THttpStatus.BadRequest, 'the request has no Connection: upgrade'));
  var Versions := Headers.Values('Sec-WebSocket-Version');
  if (Length(Versions) <> 1) or (Trim(Versions[0]) <> '13') then
    Exit(Refusal(UpgradeRequired, 'the WebSocket version must be 13'));
  var Keys := Headers.Values('Sec-WebSocket-Key');
  if (Length(Keys) <> 1) or not IsWebSocketKey(Trim(Keys[0])) then
    Exit(
      Refusal(THttpStatus.BadRequest, 'the request has no Sec-WebSocket-Key of 16 bytes in Base64')
    );
  Result := Refusal(0, '');
end;

// The host and port of an origin (scheme://host[:port]); '' for one without a host ('null').
function OriginAuthority(const Origin: string): string;
begin
  var Mark := Pos('://', Origin);
  if Mark = 0 then
    Exit('');
  Result := Copy(Origin, Mark + 3, Length(Origin));
end;

// Whether the Origin of a request with Headers may open a WebSocket (none, the server's own,
// or allowed).
function OriginAllowed(
  const Headers: THttpHeaders;
  const Allowed: TArray<string>;
  out Origin: string
): Boolean;
begin
  var Origins := Headers.Values('Origin');
  Origin := '';
  if Length(Origins) = 0 then
    Exit(True);
  Origin := string.Join(', ', Origins);
  for var Item in Allowed do
    if (Item = '*') or ((Length(Origins) = 1) and SameText(Item, Trim(Origins[0]))) then
      Exit(True);
  if Length(Origins) > 1 then
    Exit(False);
  var Authority := OriginAuthority(Trim(Origins[0]));
  Result := (Authority <> '') and SameText(Authority, Headers.Value('Host'));
end;

procedure CheckAcceptOptions(const Options: TWebSocketAcceptOptions);
begin
  CheckWebSocketOptions(Options.WebSocket);
  for var I := 0 to Length(Options.Subprotocols) - 1 do
  begin
    var Name := Options.Subprotocols[I];
    if not IsHttpToken(Name) then
      raise EArgumentException.Create(
        'TWebSocketAcceptOptions.Subprotocols: `' + Name + '` is not a valid subprotocol name'
      );
    if IsTicketSubprotocol(Name) then
      raise EArgumentException.Create(
        'TWebSocketAcceptOptions.Subprotocols: `' + Name + '` is reserved for the ticket'
      );
  end;
  for var Origin in Options.AllowedOrigins do
    if Origin = '' then
      raise EArgumentException.Create('TWebSocketAcceptOptions.AllowedOrigins: an origin is empty');
end;

const
  // The body of the answer that refuses a request Authorize did not let in (no reason is told)
  UnauthorizedText = 'unauthorized';

// Calls Authorize, if any, on Request: whether it lets the request in, and the identity it gave.
function Authorized(
  const Request: THttpServerRequest;
  const Authorize: THttpRequestAuthorizer;
  out Identity: string
): Boolean;
begin
  Identity := '';
  if not Assigned(Authorize) then
    Exit(True);
  Result := Authorize(Request, Identity);
  if not Result then
    Identity := '';
end;

// The first of the server's subprotocols that the client offered; else the mark of the ticket if
// offered (a browser gives up on an answer without a subprotocol), or ''. The server's own are
// never names of the ticket, so a ticket is not written back.
function ChooseSubprotocol(const Headers: THttpHeaders; const Spoken: TArray<string>): string;
begin
  var Offered := Headers.ListItems('Sec-WebSocket-Protocol');
  for var Name in Spoken do
    for var Item in Offered do
      if Item = Name then
        Exit(Name);
  for var Item in Offered do
    if Item = TicketMark then
      Exit(TicketMark);
  Result := '';
end;

const
  // The body of the answer that refuses a request with more than one ticket
  TicketsText = 'the request offers more than one ticket in Sec-WebSocket-Protocol';

// Whether a request offers more than one subprotocol of a ticket (puy.ticket.<ticket>).
function OffersTicketsTwice(const Headers: THttpHeaders): Boolean;
begin
  var Count := 0;
  for var Item in Headers.ListItems('Sec-WebSocket-Protocol') do
    if Item.StartsWith(TicketSubprotocolPrefix) then
      Inc(Count);
  Result := Count > 1;
end;

class function TWebSocket.IsUpgradeRequest(const Request: THttpServerRequest): Boolean;
begin
  if Request = nil then
    raise EArgumentNilException.Create('TWebSocket.IsUpgradeRequest: the request is nil');
  Result := HandshakeRefusal(Request.Method, Request.Version, Request.Headers).Text = '';
end;

class function TWebSocket.Accept(
  const Request: THttpServerRequest;
  const Handler: TProc<TWebSocket>
): THttpServerResponse;
begin
  Result := Accept(Request, TWebSocketAcceptOptions.Default, Handler);
end;

class function TWebSocket.Accept(
  const Request: THttpServerRequest;
  const Options: TWebSocketAcceptOptions;
  const Handler: TProc<TWebSocket>
): THttpServerResponse;
begin
  if Request = nil then
    raise EArgumentNilException.Create('TWebSocket.Accept: the request is nil');
  if not Assigned(Handler) then
    raise EArgumentNilException.Create('TWebSocket.Accept: the procedure is nil');
  CheckAcceptOptions(Options);
  var Refused := HandshakeRefusal(Request.Method, Request.Version, Request.Headers);
  if Refused.Text <> '' then
  begin
    Result := THttpServerResponse.Text(Refused.Text, Refused.Status);
    if Refused.Status = UpgradeRequired then
      Result.WithHeader('Sec-WebSocket-Version', '13');
    Exit;
  end;
  var Origin: string;
  if not OriginAllowed(Request.Headers, Options.AllowedOrigins, Origin) then
    Exit(
      THttpServerResponse.Text('the origin `' + Origin + '` is not allowed', THttpStatus.Forbidden)
    );
  if OffersTicketsTwice(Request.Headers) then
    Exit(THttpServerResponse.Text(TicketsText, THttpStatus.BadRequest));
  // An exception of Authorize goes to the server as the handler's: 500 and a report, or for a
  // cancellation the end of the connection without an answer.
  var Identity: string;
  if not Authorized(Request, Options.Authorize, Identity) then
    Exit(THttpServerResponse.Text(UnauthorizedText, THttpStatus.Unauthorized));
  var Subprotocol := ChooseSubprotocol(Request.Headers, Options.Subprotocols);
  var Settings := Options.WebSocket;
  Result := THttpServerResponse.Upgrade(
    'websocket',
    procedure(Connection: THttpUpgradedConnection)
    begin
      var Ws := TWebSocket.CreateServer(Connection.Stream, Settings);
      Ws.FSubprotocol := VisibleSubprotocol(Subprotocol);
      Ws.FIdentity := Identity;
      Connection.OnShutdown :=
          procedure
          begin
            Ws.GoAway;
          end;
      try
        Handler(Ws);
      except
        on E: Exception do
        begin
          // Canceled: the connection ends without a close frame
          if (E is ECanceledError) or (E is EInterrupted) then
          begin
            Ws.Abandon;
            raise;
          end;
          // The WebSocket closed, or the connection ended, before the procedure gave up: not a
          // failure of the procedure
          var Ended := (E is EWebSocketClosed) or
              ((E is ESocketError) and (Ws.State = TWebSocketState.Closed));
          Ws.EndAccepted(TWebSocketCloseCode.InternalError);
          if Ended then
            Exit;
          raise;
        end;
      end;
      Ws.EndAccepted(TWebSocketCloseCode.NormalClosure);
    end
  ).WithHeader(
    'Sec-WebSocket-Accept',
    AcceptValue(Trim(Request.Headers.Value('Sec-WebSocket-Key')))
  );
  if Subprotocol <> '' then
    Result.WithHeader('Sec-WebSocket-Protocol', Subprotocol);
end;
