const
  TicketLoggerName = 'puy.auth';
  // The largest signature a ticket carries, in bytes
  MaxTicketSignature = 512;
  MaxTicketIdentity = 256;
  TicketNonceSize = 16;

type
  // The nonce of a used ticket and the time (UNIX milliseconds) after which it can be forgotten.
  TTicketReplayEntry = record
    Nonce: string;
    ExpiresAt: Int64;
  end;

  // The standard table of used nonces, in memory. Its operations do not wait, so the tasks of
  // an isolate cannot interleave in them.
  TMemoryTicketReplayStore = class(TRefObject, IAuthTicketReplayStore)
  private
    FEntries: TDictionary<string, Int64>;
    // The entries in the order they were added, to forget the expired ones from the front
    FOrder: TQueue<TTicketReplayEntry>;
    FMaxEntries: Integer;
    // No later than the earliest expiry in the table (set by a sweep of the whole table, lowered
    // by the entries added since): no sweep finds anything to forget before then
    FNextSweep: Int64;
    procedure Sweep(Now: Int64);
  public
    constructor Create(MaxEntries: Integer);
    destructor Destroy; override;
    function TryUse(const Nonce: string; ExpiresAt: Int64): Boolean;
  end;

constructor TMemoryTicketReplayStore.Create(MaxEntries: Integer);
begin
  inherited Create;
  FEntries := TDictionary<string, Int64>.Create;
  FOrder := TQueue<TTicketReplayEntry>.Create;
  FMaxEntries := MaxEntries;
  FNextSweep := Low(Int64);
end;

destructor TMemoryTicketReplayStore.Destroy;
begin
  FEntries.Free;
  FOrder.Free;
  inherited;
end;

procedure TMemoryTicketReplayStore.Sweep(Now: Int64);
begin
  var Kept := TQueue<TTicketReplayEntry>.Create;
  FNextSweep := High(Int64);
  while FOrder.Count > 0 do
  begin
    var Entry := FOrder.Dequeue;
    if Entry.ExpiresAt < Now then
      FEntries.Remove(Entry.Nonce)
    else
    begin
      Kept.Enqueue(Entry);
      if Entry.ExpiresAt < FNextSweep then
        FNextSweep := Entry.ExpiresAt;
    end;
  end;
  FOrder.Free;
  FOrder := Kept;
end;

function TMemoryTicketReplayStore.TryUse(const Nonce: string; ExpiresAt: Int64): Boolean;
begin
  var Now := TInstant.Now.ToUnixMillis;
  // The entries are added with expiries in about the same order: forget from the front
  while (FOrder.Count > 0) and (FOrder.Peek.ExpiresAt < Now) do
    FEntries.Remove(FOrder.Dequeue.Nonce);
  if FEntries.ContainsKey(Nonce) then
    Exit(False);
  if (FEntries.Count >= FMaxEntries) and (Now > FNextSweep) then
    Sweep(Now);
  // Full: refuse new tickets until room is made, rather than forget a nonce still valid
  if FEntries.Count >= FMaxEntries then
    Exit(False);
  FEntries.Add(Nonce, ExpiresAt);
  if ExpiresAt < FNextSweep then
    FNextSweep := ExpiresAt;
  var Entry := Default(TTicketReplayEntry);
  Entry.Nonce := Nonce;
  Entry.ExpiresAt := ExpiresAt;
  FOrder.Enqueue(Entry);
  Result := True;
end;

// Whether S is the Base64URL form, without padding, of some bytes, written as the encoder
// writes them (no other spelling of the same bytes passes); the bytes in Bytes.
function TryDecodeTicketField(const S: string; out Bytes: TBytes): Boolean;
begin
  Bytes := nil;
  if Length(S) mod 4 = 1 then
    Exit(False);
  for var C in S do
    if not (C in ['A'..'Z', 'a'..'z', '0'..'9', '-', '_']) then
      Exit(False);
  try
    Bytes := TNetEncoding.Base64URL.DecodeStringToBytes(S);
  except
    on EEncodingError do
      Exit(False);
  end;
  Result := TNetEncoding.Base64URL.EncodeBytesToString(Bytes) = S;
end;

// Whether S is the expiry of a ticket: 1 to 11 decimal digits without a leading 0.
function TryReadTicketExpiry(const S: string; out Seconds: Int64): Boolean;
begin
  Seconds := 0;
  if (Length(S) < 1) or (Length(S) > 11) or (S[1] = '0') then
    Exit(False);
  for var C in S do
  begin
    if not (C in ['0'..'9']) then
      Exit(False);
    Seconds := Seconds * 10 + (Ord(C) - Ord('0'));
  end;
  Result := True;
end;

// The bytes a ticket's signature covers: Prefix is the ticket up to (not including) the '.'
// before the signature.
function TicketSignedData(const Audience, Prefix: string): TBytes;
begin
  Result := TEncoding.UTF8.GetBytes('puy-ticket'#10 + Audience + #10 + Prefix);
end;

{ TAuthTicketOptions }

// Default inside the record names TAuthTicketOptions.Default.
function ZeroAuthTicketOptions: TAuthTicketOptions;
begin
  Result := Default(TAuthTicketOptions);
end;

class function TAuthTicketOptions.Default: TAuthTicketOptions;
begin
  Result := ZeroAuthTicketOptions;
  Result.Lifetime := 30000;
  Result.ClockSkew := 5000;
  Result.AllowQueryTicket := True;
  Result.MaxReplayEntries := 100000;
end;

{ TAuthTickets }

constructor TAuthTickets.Create(const Key: TBytes);
begin
  inherited Create;
  Init(
    [TAuthTicketSigners.Hmac(THashAlgorithm.haSHA256, 'default', Key)],
    TAuthTicketOptions.Default,
    nil
  );
end;

constructor TAuthTickets.Create(const Signers: array of IAuthTicketSigner);
begin
  inherited Create;
  Init(Signers, TAuthTicketOptions.Default, nil);
end;

constructor TAuthTickets.Create(
  const Signers: array of IAuthTicketSigner;
  const Options: TAuthTicketOptions;
  const Store: IAuthTicketReplayStore
);
begin
  inherited Create;
  Init(Signers, Options, Store);
end;

procedure TAuthTickets.Init(
  const Signers: array of IAuthTicketSigner;
  const Options: TAuthTicketOptions;
  const Store: IAuthTicketReplayStore
);
begin
  if Length(Signers) = 0 then
    raise EArgumentException.Create('TAuthTickets.Create: the list of signers is empty');
  SetLength(FSigners, Length(Signers));
  for var I := 0 to High(Signers) do
  begin
    var Signer := Signers[I];
    if Signer = nil then
      raise EArgumentException.CreateFmt('TAuthTickets.Create: the signer %d is nil', [I]);
    var Algorithm := Signer.Algorithm;
    var KeyId := Signer.KeyId;
    CheckTicketAlgorithm('TAuthTickets.Create', Algorithm);
    CheckTicketKeyId('TAuthTickets.Create', KeyId);
    for var J := 0 to I - 1 do
      if (FSigners[J].Algorithm = Algorithm) and (FSigners[J].KeyId = KeyId) then
        raise EArgumentException.CreateFmt(
          'TAuthTickets.Create: two signers have the algorithm ''%s'' and the key id ''%s''',
          [Algorithm, KeyId]
        );
    FSigners[I] := Signer;
  end;
  if (Options.Lifetime < 1000) or (Options.Lifetime > 300000) then
    raise EArgumentOutOfRangeException.CreateFmt(
      'TAuthTickets.Create: the lifetime %d is not between 1000 and 300000 milliseconds',
      [Options.Lifetime]
    );
  if (Options.ClockSkew < 0) or (Options.ClockSkew > 300000) then
    raise EArgumentOutOfRangeException.CreateFmt(
      'TAuthTickets.Create: the clock skew %d is not between 0 and 300000 milliseconds',
      [Options.ClockSkew]
    );
  if Options.MaxReplayEntries < 1 then
    raise EArgumentOutOfRangeException.CreateFmt(
      'TAuthTickets.Create: the size of the replay table %d is less than 1',
      [Options.MaxReplayEntries]
    );
  FOptions := Options;
  if Store <> nil then
    FStore := Store
  else
    FStore := TMemoryTicketReplayStore.Create(Options.MaxReplayEntries);
end;

procedure TAuthTickets.Refuse(const Reason, Audience: string);
begin
  TLog.Logger(TicketLoggerName).Debug('ticket refused: ' + Reason, ['audience', Audience]);
end;

function TAuthTickets.Issue(const Identity, Audience: string): string;
begin
  var Signer := FSigners[0];
  if not Signer.CanSign then
    raise EInvalidOperation.CreateFmt(
      'TAuthTickets.Issue: the first signer (%s, %s) cannot sign',
      [Signer.Algorithm, Signer.KeyId]
    );
  var IdentityBytes := TEncoding.UTF8Strict.GetBytes(Identity);
  if Length(IdentityBytes) > MaxTicketIdentity then
    raise EArgumentException.CreateFmt(
      'TAuthTickets.Issue: the identity has %d bytes in UTF-8, more than %d',
      [Length(IdentityBytes), MaxTicketIdentity]
    );
  var Expires := (TInstant.Now.ToUnixMillis + FOptions.Lifetime) div 1000;
  var Prefix := Signer.Algorithm + '.' + Signer.KeyId + '.' +
      TNetEncoding.Base64URL.EncodeBytesToString(IdentityBytes) + '.' + IntToStr(Expires) + '.' +
      TNetEncoding.Base64URL.EncodeBytesToString(TCryptoRandom.Bytes(TicketNonceSize));
  var Signature := Signer.Sign(TicketSignedData(Audience, Prefix));
  if (Length(Signature) < 1) or (Length(Signature) > MaxTicketSignature) then
    raise EInvalidOperation.CreateFmt(
      'TAuthTickets.Issue: the signer (%s, %s) made a signature of %d bytes, not 1 to %d',
      [Signer.Algorithm, Signer.KeyId, Length(Signature), MaxTicketSignature]
    );
  Result := Prefix + '.' + TNetEncoding.Base64URL.EncodeBytesToString(Signature);
end;

function TAuthTickets.Verify(const Ticket, Audience: string; var Identity: string): Boolean;
begin
  Identity := '';
  Result := False;
  // The shape: six fields, each of its characters and length
  var Fields := Ticket.Split(['.']);
  if Length(Fields) <> 6 then
  begin
    Refuse('the ticket does not have six fields', Audience);
    Exit;
  end;
  var IdentityBytes: TBytes;
  var Nonce: TBytes;
  var Signature: TBytes;
  var Expires: Int64;
  if not IsTicketAlgorithmName(Fields[0]) or not IsTicketKeyId(Fields[1]) or
      not TryDecodeTicketField(Fields[2], IdentityBytes) or
      (Length(IdentityBytes) > MaxTicketIdentity) or
      not TryReadTicketExpiry(Fields[3], Expires) or
      not TryDecodeTicketField(Fields[4], Nonce) or (Length(Nonce) <> TicketNonceSize) or
      not TryDecodeTicketField(Fields[5], Signature) or (Length(Signature) < 1) or
      (Length(Signature) > MaxTicketSignature) then
  begin
    Refuse('a field of the ticket is malformed', Audience);
    Exit;
  end;
  var Name: string;
  try
    Name := TEncoding.UTF8Strict.GetString(IdentityBytes);
  except
    on EEncodingError do
    begin
      Refuse('the identity is not UTF-8', Audience);
      Exit;
    end;
  end;
  // The signer by the pair of names, among those given to Create only
  var Signer: IAuthTicketSigner := nil;
  for var Candidate in FSigners do
    if (Candidate.Algorithm = Fields[0]) and (Candidate.KeyId = Fields[1]) then
    begin
      Signer := Candidate;
      Break;
    end;
  if Signer = nil then
  begin
    Refuse(
      'no signer has the algorithm ''' + Fields[0] + ''' and the key id ''' + Fields[1] +
          '''',
      Audience
    );
    Exit;
  end;
  var Prefix := Copy(Ticket, 1, Length(Ticket) - Length(Fields[5]) - 1);
  if not Signer.Verify(TicketSignedData(Audience, Prefix), Signature) then
  begin
    Refuse('the signature does not match', Audience);
    Exit;
  end;
  var Now := TInstant.Now.ToUnixMillis;
  var ExpiresAt := Expires * 1000;
  if Now > ExpiresAt + FOptions.ClockSkew then
  begin
    Refuse('the ticket expired', Audience);
    Exit;
  end;
  if ExpiresAt - Now > FOptions.Lifetime + FOptions.ClockSkew then
  begin
    Refuse('the ticket expires later than the lifetime allows', Audience);
    Exit;
  end;
  if not FStore.TryUse(Fields[4], ExpiresAt + FOptions.ClockSkew) then
  begin
    Refuse('the replay table refused the nonce (used before, or the table is full)', Audience);
    Exit;
  end;
  Identity := Name;
  Result := True;
end;

function TAuthTickets.VerifyRequest(
  const Request: THttpServerRequest;
  const Audience: string;
  var Identity: string
): Boolean;
begin
  Identity := '';
  var Token := '';
  if not ReadToken(Request, FOptions.AllowQueryTicket, Token) or (Token = '') then
  begin
    Refuse('the request carries no ticket, or more than one', Audience);
    Exit(False);
  end;
  Result := Verify(Token, Audience, Identity);
end;

function TAuthTickets.Authorizer(const Audience: string): THttpRequestAuthorizer;
begin
  var Tickets := Self;
  Result :=
      function(const Request: THttpServerRequest; var Identity: string): Boolean
      begin
        Result := Tickets.VerifyRequest(Request, Audience, Identity);
      end;
end;

class function TAuthTickets.ReadToken(
  const Request: THttpServerRequest;
  AllowQuery: Boolean;
  var Token: string
): Boolean;
begin
  Token := '';
  // The subprotocols offered: the names after puy.ticket.
  var HasSubprotocol := False;
  var SubprotocolToken := '';
  for var Name in Request.Headers.ListItems('Sec-WebSocket-Protocol') do
    if Name.StartsWith(TicketSubprotocolPrefix) then
    begin
      if HasSubprotocol then
        Exit(False);
      HasSubprotocol := True;
      SubprotocolToken := Copy(Name, Length(TicketSubprotocolPrefix) + 1, Length(Name));
    end;
  if HasSubprotocol then
  begin
    Token := SubprotocolToken;
    Exit(Token <> '');
  end;
  if not AllowQuery then
    Exit(True);
  var Values := Request.QueryParams('ticket');
  case Length(Values) of
    0: Exit(True);
    1:
    begin
      Token := Values[0];
      Exit(Token <> '');
    end;
  end;
  Result := False;
end;
