program CallValues;

// JavaScript calls the functions the program exposes with Puy.Browser (docs/design/wasm.md 4.8;
// the script `call_values` of crates/puy-testsuite/web/run.mjs): values both ways as JSON, byte
// arrays (TJSONBytes) as arguments and in results, nested or not, the exceptions of a function
// and of a name not exposed as rejections, values the glue refuses, a call that waits for a later
// one (each call runs in a task of its own), and Stop from a function, after which Run returns.

uses
  Puy.Browser,
  Puy.Isolates,
  System.JSON,
  System.SysUtils;

var
  Released: TChannel<string>;

function Print(const Args: TJSONArray): TJSONValue;
begin
  WriteLn(Args[0].Value);
  Result := nil;
end;

function Add(const Args: TJSONArray): TJSONValue;
begin
  Result := TJSONNumber.Create(Args[0].GetValue<Integer>('') + Args[1].GetValue<Integer>(''));
end;

function Echo(const Args: TJSONArray): TJSONValue;
begin
  Result := Args;
end;

function Reverse(const Args: TJSONArray): TJSONValue;
begin
  var Data := (Args[0] as TJSONBytes).Bytes;
  var Reversed: TBytes;
  SetLength(Reversed, Length(Data));
  for var I := 0 to High(Data) do
    Reversed[High(Data) - I] := Data[I];
  Result := TJSONBytes.Create(Reversed);
end;

// The classes of the values passed, and the bytes of `data` back inside an object
function Describe(const Args: TJSONArray): TJSONValue;
begin
  var Obj := Args[0] as TJSONObject;
  var Data := Obj.GetValue('data');
  var List := Obj.GetValue('list') as TJSONArray;
  var Text := Data.ClassName + ' ' + Data.ToJSON + ' ' + List[0].ClassName + ' '
    + IntToStr(Length((List[0] as TJSONBytes).Bytes));
  Result := TJSONObject.Create
    .AddPair('text', Text)
    .AddPair('bytes', TJSONBytes.Create((Data as TJSONBytes).Bytes));
end;

function Fail(const Args: TJSONArray): TJSONValue;
begin
  raise EConvertError.Create('bad value');
end;

function Wait(const Args: TJSONArray): TJSONValue;
begin
  Result := TJSONString.Create('released by ' + Released.Receive);
end;

function Release(const Args: TJSONArray): TJSONValue;
begin
  Released.Send(Args[0].Value);
  Result := TJSONBool.Create(True);
end;

function Stop(const Args: TJSONArray): TJSONValue;
begin
  WriteLn('stop');
  TBrowser.Stop;
  Result := nil;
end;

begin
  Released := TChannel<string>.Create;
  TBrowser.Expose('print', Print);
  TBrowser.Expose('add', Add);
  TBrowser.Expose('echo', Echo);
  TBrowser.Expose('reverse', Reverse);
  TBrowser.Expose('describe', Describe);
  TBrowser.Expose('fail', Fail);
  TBrowser.Expose('wait', Wait);
  TBrowser.Expose('release', Release);
  TBrowser.Expose('stop', Stop);
  WriteLn('run');
  TBrowser.Run;
  WriteLn('run returned');
  // Stop out of Run does nothing
  TBrowser.Stop;
end.
