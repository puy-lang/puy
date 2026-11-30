program ParallelMap;

// TParallel.Map and TParallel.For hand the items to the isolates of a pool
// (docs/spec/isolates.md 17): Map gives the results in the order of the items, whatever isolate
// ran them; the captured variables and the items are copied, and so are the results (strings,
// records, arrays). For calls the procedure for each integer of the range, sending the results
// back through a channel. Calls in an isolate of the pool run in order there, and the isolates
// of the pool are used again by the next call. The parts that tell the isolates apart ask for two
// isolates, so that the pool is used on every target (with one thread, a call that does not ask
// runs in order in the calling isolate: isolates.md 17.4).

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates;

type
  TReport = record
    Name: string;
    Square: Integer;
    Digits: TArray<Integer>;
  end;

var
  // Each isolate has its own (isolates.md 17.4: not to be relied on)
  Global: Integer;

function Twice(const X: Integer): Integer;
begin
  Result := X * 2;
end;

procedure Main;
var
  Prefix: string;
  Words: TArray<string>;
  Reports: TArray<TReport>;
  Numbers: TArray<Integer>;
  Results: TChannel<Integer>;
  Options: TParallelOptions;
  Sum, Count: Integer;
  Line: string;
begin
  Prefix := 'item-';
  Words := TParallel.Map<Integer, string>([3, 1, 4, 1, 5, 9, 2, 6],
    function(const X: Integer): string
    begin
      Result := Prefix + IntToStr(X);
    end);
  WriteLn(string.Join(' ', Words));

  Reports := TParallel.Map<string, TReport>(['ab', 'cde', ''],
    function(const S: string): TReport
    var
      I: Integer;
    begin
      Result := Default(TReport);
      Result.Name := UpperCase(S);
      Result.Square := Length(S) * Length(S);
      SetLength(Result.Digits, Length(S));
      for I := 0 to High(Result.Digits) do
        Result.Digits[I] := Ord(S[I + 1]) - Ord('a');
    end);
  for var R in Reports do
  begin
    Line := '[' + R.Name + '] ' + IntToStr(R.Square) + ':';
    for var D in R.Digits do
      Line := Line + ' ' + IntToStr(D);
    WriteLn(Line);
  end;

  // A global routine; a thousand items in chunks of the default size
  SetLength(Numbers, 1000);
  for var I := 0 to High(Numbers) do
    Numbers[I] := I;
  Numbers := TParallel.Map<Integer, Integer>(Numbers, Twice);
  Sum := 0;
  for var N in Numbers do
    Sum := Sum + N;
  WriteLn(Length(Numbers), ' ', Numbers[0], ' ', Numbers[999], ' ', Sum);

  // The options: one isolate, chunks of 3
  Options := Default(TParallelOptions);
  Options.MaxIsolates := 1;
  Options.ChunkSize := 3;
  Numbers := TParallel.Map<Integer, Integer>([10, 20, 30, 40, 50, 60, 70],
    function(const X: Integer): Integer
    begin
      Result := X + 1;
    end, Options);
  WriteLn(Length(Numbers), ' ', Numbers[0], ' ', Numbers[6]);

  // For: the results come back through a channel
  Results := TChannel<Integer>.Create(100);
  TParallel.&For(1, 100,
    procedure(const I: Integer)
    begin
      Results.Send(I * I);
    end);
  Results.Close;
  Sum := 0;
  Count := 0;
  for var V in Results do
  begin
    Sum := Sum + V;
    Inc(Count);
  end;
  WriteLn(Count, ' ', Sum);

  // Nothing to do: no isolate is started
  WriteLn(Length(TParallel.Map<Integer, Integer>([], Twice)));
  TParallel.&For(5, 4,
    procedure(const I: Integer)
    begin
      WriteLn('never');
    end);

  // In an isolate of the pool: the isolate's name, and a call there runs in order
  Options := Default(TParallelOptions);
  Options.MaxIsolates := 2;
  Words := TParallel.Map<Integer, string>([1, 2],
    function(const X: Integer): string
    var
      Inner: TArray<Integer>;
    begin
      Inner := TParallel.Map<Integer, Integer>([X, X * 10],
        function(const Y: Integer): Integer
        begin
          Result := Y + 1;
        end);
      Result := TIsolate.Name + ' ' + BoolToStr(TIsolate.IsMain, True) + ' ' +
        IntToStr(Inner[0]) + ',' + IntToStr(Inner[1]);
    end, Options);
  WriteLn(Words[0], ' / ', Words[1]);

  // The global variables written in the pool are the pool's own
  Global := 1;
  TParallel.&For(1, 3,
    procedure(const I: Integer)
    begin
      Global := 100 + I;
    end, Options);
  WriteLn(Global);
end;

begin
  Main;
end.
