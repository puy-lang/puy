unit Puy.Browser;

// The calls of Pascal functions from JavaScript in the browser
// (docs/spec/stdlib/Puy.Browser/README.md): TBrowser.Expose names a function, TBrowser.Run takes
// the calls and runs each in a task of its own until TBrowser.Stop, and the values cross as JSON
// (System.JSON), a byte array as a TJSONBytes.

interface

uses
  System.JSON,
  System.SysUtils;

type
  // A function JavaScript calls: the arguments of the call, and its result (nil: undefined).
  TBrowserFunction = reference to function(const Args: TJSONArray): TJSONValue;

  // A byte array among the values of a call (a Uint8Array in JavaScript). As a TJSONString, its
  // Value (and its text in ToJSON) is the Base64 of the bytes.
  TJSONBytes = class(TJSONString)
  private
    FBytes: TBytes;
  protected
    function GetText: string; override;
  public
    constructor Create(const Bytes: TBytes);
    property Bytes: TBytes read FBytes;
  end;

  TBrowser = class
  public
    // Lets JavaScript call Fn by Name (another function of the same name is replaced).
    class procedure Expose(const Name: string; const Fn: TBrowserFunction); static;
    // Takes the calls from JavaScript and runs each in a task of its own, until Stop or the
    // cancellation of the calling task; returns once the calls taken have been answered.
    class procedure Run; static;
    // Makes Run stop taking calls. Nothing when Run is not running.
    class procedure Stop; static;
  end;

implementation

uses
  // The Rust part of the unit (crates/puy-stdlib-ext; docs/design/stdlib.md 3.1)
  Puy.Browser.Native,
  Puy.Tasks,
  System.Generics.Collections,
  System.NetEncoding;

const
  // The only key of the object that stands for a byte array in the JSON of a call and of its
  // answer; its value is the index of the byte array
  BytesKey = #0;
  // The depth of the values, as System.JSON's
  MaxDepth = 512;

var
  Functions: TDictionary<string, TBrowserFunction>;
  Running: Boolean;

{ TJSONBytes }

constructor TJSONBytes.Create(const Bytes: TBytes);
begin
  inherited Create('');
  FBytes := Bytes;
end;

function TJSONBytes.GetText: string;
begin
  Result := TNetEncoding.Base64.EncodeBytesToString(FBytes);
end;

{ The values of the calls }

procedure CheckDepth(Depth: Integer);
begin
  if Depth > MaxDepth then
    raise EJSONException.Create('maximum nesting depth of 512 exceeded');
end;

// Value with the objects that stand for byte arrays replaced by TJSONBytes of Bytes.
function Restore(const Value: TJSONValue; const Bytes: TArray<TBytes>; Depth: Integer): TJSONValue;
begin
  CheckDepth(Depth);
  Result := Value;
  if Value is TJSONArray then
  begin
    var Items := TJSONArray(Value);
    var Copy := TJSONArray.Create;
    for var Item in Items do
      Copy.AddElement(Restore(Item, Bytes, Depth + 1));
    Result := Copy;
  end
  else if Value is TJSONObject then
  begin
    var Obj := TJSONObject(Value);
    if (Obj.Count = 1) and (Obj.Pairs[0].JsonString.Value = BytesKey) then
      Exit(TJSONBytes.Create(Bytes[StrToInt(Obj.Pairs[0].JsonValue.Value)]));
    for var I := 0 to Obj.Count - 1 do
    begin
      var Pair := Obj.Pairs[I];
      // Replaces the value in its place
      Obj.AddPair(Pair.JsonString.Value, Restore(Pair.JsonValue, Bytes, Depth + 1));
    end;
  end;
end;

// Value with each TJSONBytes added to Bytes and replaced by the object that stands for it: Value
// itself if it has none (a copy of the arrays and objects that have one).
function Prepare(const Value: TJSONValue; const Bytes: TList<TBytes>; Depth: Integer): TJSONValue;
begin
  CheckDepth(Depth);
  Result := Value;
  if Value is TJSONBytes then
  begin
    Bytes.Add(TJSONBytes(Value).Bytes);
    Result := TJSONObject.Create.AddPair(BytesKey, TJSONNumber.Create(Bytes.Count - 1));
  end
  else if Value is TJSONArray then
  begin
    var Items := TJSONArray(Value);
    var Copy: TJSONArray := nil;
    for var I := 0 to Items.Count - 1 do
    begin
      var Item := Prepare(Items[I], Bytes, Depth + 1);
      if (Copy = nil) and (Item <> Items[I]) then
      begin
        Copy := TJSONArray.Create;
        for var J := 0 to I - 1 do
          Copy.AddElement(Items[J]);
      end;
      if Copy <> nil then
        Copy.AddElement(Item);
    end;
    if Copy <> nil then
      Result := Copy;
  end
  else if Value is TJSONObject then
  begin
    var Obj := TJSONObject(Value);
    var Copy: TJSONObject := nil;
    for var I := 0 to Obj.Count - 1 do
    begin
      var Pair := Obj.Pairs[I];
      if Pair.JsonString.Value = BytesKey then
        raise EJSONException.Create(
          'TBrowser: an object with the key #0 cannot be passed to JavaScript'
        );
      var Item := Prepare(Pair.JsonValue, Bytes, Depth + 1);
      if (Copy = nil) and (Item <> Pair.JsonValue) then
      begin
        Copy := TJSONObject.Create;
        for var J := 0 to I - 1 do
          Copy.AddPair(Obj.Pairs[J].JsonString.Value, Obj.Pairs[J].JsonValue);
      end;
      if Copy <> nil then
        Copy.AddPair(Pair.JsonString.Value, Item);
    end;
    if Copy <> nil then
      Result := Copy;
  end;
end;

// Calls the function of Call and answers it with the result or the exception.
procedure Serve(const Call: TIncomingCall);
begin
  try
    var Fn: TBrowserFunction := nil;
    if (Functions = nil) or not Functions.TryGetValue(Call.Name, Fn) then
      raise EArgumentException.Create(
        'TBrowser: no function is exposed as "' + Call.Name + '"'
      );
    var Args := TJSONValue.Parse(Call.Args) as TJSONArray;
    if Length(Call.Bytes) > 0 then
      Args := Restore(Args, Call.Bytes, 0) as TJSONArray;
    var Value := Fn(Args);
    var Bytes := TList<TBytes>.Create;
    try
      var Json := '';
      if Value <> nil then
        Json := Prepare(Value, Bytes, 0).ToJSON;
      ReplyValue(Call.Id, Json, Bytes.ToArray);
    finally
      Bytes.Free;
    end;
  except
    on E: Exception do
      ReplyError(Call.Id, E.ClassName, E.Message);
  end;
end;

// Runs Serve(Call) in a task of Group.
procedure StartServe(const Group: TTaskGroup; const Call: TIncomingCall);
begin
  Group.Future(
    procedure
    begin
      Serve(Call);
    end
  );
end;

{ TBrowser }

class procedure TBrowser.Expose(const Name: string; const Fn: TBrowserFunction);
begin
  if Name = '' then
    raise EArgumentException.Create('TBrowser.Expose: the name is empty');
  if not Assigned(Fn) then
    raise EArgumentNilException.Create('TBrowser.Expose: the function is nil');
  if Functions = nil then
    Functions := TDictionary<string, TBrowserFunction>.Create;
  Functions.AddOrSetValue(Name, Fn);
end;

class procedure TBrowser.Run;
begin
  if not HasCalls then
    raise ENotSupportedException.Create('TBrowser.Run: the host takes no calls from JavaScript');
  if Running then
    raise EInvalidOperation.Create('TBrowser.Run: Run is already running');
  Running := True;
  try
    ResumeReceiving;
    TTask.Group(
      procedure(G: TTaskGroup)
      begin
        while True do
        begin
          var Call := ReceiveCall;
          if not Call.Received then
            Break;
          StartServe(G, Call);
        end;
      end
    );
  finally
    Running := False;
  end;
end;

class procedure TBrowser.Stop;
begin
  if Running then
    StopReceiving;
end;

initialization

finalization
  FreeAndNil(Functions);
end.
