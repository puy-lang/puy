program CallFromJs;

// JavaScript calls Pascal (docs/guide/web.md, Puy.Browser): the program exposes functions by
// name and waits for the calls with TBrowser.Run; the page calls them with `run.call` and gets
// a Promise of the result. Values travel as JSON (System.JSON), byte arrays as TJSONBytes.
//
// Build it with `puy build --target web call_from_js.pas`, then put call_from_js.html (as
// index.html) and call_from_js.mjs next to what it wrote: the page imports the module, which
// makes the calls.

uses
  Puy.Browser,
  System.JSON,
  System.SysUtils;

begin
  // A string in, a string out
  TBrowser.Expose(
    'greet',
    function(const Args: TJSONArray): TJSONValue
    begin
      var Name := Args[0].Value;
      WriteLn('greet ', Name);
      Result := TJSONString.Create('Hello, ' + Name + ', from Pascal');
    end
  );
  // An array of numbers in, an object out; an exception rejects the call's Promise
  TBrowser.Expose(
    'stats',
    function(const Args: TJSONArray): TJSONValue
    begin
      var Numbers := Args[0] as TJSONArray;
      if Numbers.Count = 0 then
        raise EArgumentException.Create('stats needs at least one number');
      var Sum := 0.0;
      for var N in Numbers do
        Sum := Sum + N.GetValue<Double>('');
      WriteLn('stats of ', Numbers.Count, ' numbers');
      var Answer := TJSONObject.Create;
      Answer.AddPair('count', TJSONNumber.Create(Numbers.Count));
      Answer.AddPair('sum', TJSONNumber.Create(Sum));
      Answer.AddPair('mean', TJSONNumber.Create(Sum / Numbers.Count));
      Result := Answer;
    end
  );
  // Bytes both ways: a Uint8Array arrives as TJSONBytes, and a TJSONBytes in the result
  // becomes a Uint8Array
  TBrowser.Expose(
    'reverse',
    function(const Args: TJSONArray): TJSONValue
    begin
      var Data := (Args[0] as TJSONBytes).Bytes;
      WriteLn('reverse ', Length(Data), ' bytes');
      var Reversed: TBytes;
      SetLength(Reversed, Length(Data));
      for var I := 0 to High(Data) do
        Reversed[High(Data) - I] := Data[I];
      Result := TJSONBytes.Create(Reversed);
    end
  );
  // The page says when it is done: Run returns once the calls it took have answered
  TBrowser.Expose(
    'stop',
    function(const Args: TJSONArray): TJSONValue
    begin
      TBrowser.Stop;
      Result := nil;
    end
  );
  WriteLn('waiting for calls');
  TBrowser.Run;
  WriteLn('done');
end.
