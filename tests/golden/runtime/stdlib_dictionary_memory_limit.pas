// puy-test: memory-limit=512k
program StdlibDictionaryMemoryLimit;

// A dictionary with no room to grow (EOutOfMemory in `Add`) or for the new arrays of `Clear` stays
// usable, whichever of its arrays there was no room for (collections.md 3.5): the entries are as
// they were, in order, also with holes among them, and adding goes on once there is room. The
// room left is swept, so that each of the arrays is the one there is no room for.

uses
  System.Generics.Collections,
  System.SysUtils;

// The entry of the index I leaves once the next one is added
function Leaves(I: Integer): Boolean;
begin
  Result := I mod 5 = 2;
end;

// Leaves Size bytes fewer of the memory
procedure Take(var Taken: TBytes; Size: Integer);
begin
  SetLength(Taken, Size);
end;

// Whether D holds the first N entries of Keys and Values but those that left
function Holds<K, V>(
  D: TDictionary<K, V>;
  const Keys: TArray<K>;
  const Values: TArray<V>;
  N: Integer
): Boolean;
var
  I: Integer;
begin
  I := 0;
  for var P in D do
  begin
    if Leaves(I) and (I < N - 1) then
      Inc(I);
    if (I >= N) or not KeyEquals<K>(P.Key, Keys[I]) or not KeyEquals<V>(P.Value, Values[I]) then
      Exit(False);
    if not KeyEquals<V>(D[Keys[I]], Values[I]) then
      Exit(False);
    Inc(I);
  end;
  Result := I = N;
end;

// Adds the entries from N on; N is the number added when there is no room for more
procedure Fill<K, V>(
  D: TDictionary<K, V>;
  const Keys: TArray<K>;
  const Values: TArray<V>;
  var N: Integer
);
begin
  while N < Length(Keys) do
  begin
    D.Add(Keys[N], Values[N]);
    Inc(N);
    if (N > 1) and Leaves(N - 2) then
      D.Remove(Keys[N - 2]);
  end;
end;

procedure Sweep<K, V>(
  const Name: string;
  const Keys: TArray<K>;
  const Values: TArray<V>
);
var
  D: TDictionary<K, V>;
  Taken: TBytes;
  Size, N, Failed, Runs, Kept, Finished: Integer;
begin
  Taken := nil;
  Failed := 0;
  Runs := 0;
  Kept := 0;
  Finished := 0;
  Size := 500000;
  while Size < 520000 do
  begin
    Inc(Runs);
    D := TDictionary<K, V>.Create;
    N := 0;
    try
      Take(Taken, Size);
      Fill<K, V>(D, Keys, Values, N);
    except
      on EOutOfMemory do
      begin
        Inc(Failed);
        Take(Taken, 0);
        if Holds<K, V>(D, Keys, Values, N) then
          Inc(Kept);
      end;
    end;
    // Again with as little room, then with enough
    try
      Take(Taken, Size);
      Fill<K, V>(D, Keys, Values, N);
    except
      on EOutOfMemory do
      begin
      end;
    end;
    Take(Taken, 0);
    Fill<K, V>(D, Keys, Values, N);
    if Holds<K, V>(D, Keys, Values, Length(Keys)) then
      Inc(Finished);
    D.Free;
    Inc(Size, 200);
  end;
  WriteLn(
    Name,
    ': failed ',
    Failed > 20,
    ', kept ',
    Kept = Failed,
    ', finished ',
    Finished = Runs
  );
end;

procedure Clearing<K, V>(const Name: string; const Keys: TArray<K>; const Values: TArray<V>);
var
  D: TDictionary<K, V>;
  Taken: TBytes;
  N, Size: Integer;
  Cleared: Boolean;
begin
  Taken := nil;
  D := TDictionary<K, V>.Create;
  N := 0;
  Fill<K, V>(D, Keys, Values, N);
  // All the room but less than 256 bytes
  Size := 256;
  try
    while True do
    begin
      Take(Taken, Size);
      Inc(Size, 256);
    end;
  except
    on EOutOfMemory do
    begin
    end;
  end;
  Cleared := True;
  try
    D.Clear;
  except
    on EOutOfMemory do
      Cleared := False;
  end;
  Take(Taken, 0);
  Write(Name, ': cleared ', Cleared, ', count ', D.Count);
  N := 0;
  Fill<K, V>(D, Keys, Values, N);
  WriteLn(', filled ', Holds<K, V>(D, Keys, Values, N));
  D.Free;
end;

// A capacity past the greatest power of 2 an Integer holds: no room for it either
procedure Huge;
var
  D: TDictionary<Byte, Byte>;
begin
  D := TDictionary<Byte, Byte>.Create;
  D.Add(1, 2);
  try
    D.Capacity := MaxInt;
  except
    on E: EOutOfMemory do
      Write(E.Message, ', ');
  end;
  D.Add(3, 4);
  WriteLn('capacity ', D.Capacity, ', ', D[1], ' ', D[3]);
  D.Free;
end;

type
  TItem = class
  public
    destructor Destroy; override;
  end;

var
  Destroyed: Integer;

destructor TItem.Destroy;
begin
  Inc(Destroyed);
  inherited;
end;

// `Clear` of a dictionary that owns its values frees each of them once it is empty, also when
// there is no room for its new arrays (9.4, 9.5); with no room to list the entries first, nothing
// changes. The room left is swept to meet both.
procedure ClearingOwned;
const
  COUNT = 200;
var
  Taken: TBytes;
  Spare, Emptied, Kept, Wrong: Integer;
  Failed: Boolean;
begin
  Taken := nil;
  Emptied := 0;
  Kept := 0;
  Wrong := 0;
  Spare := 0;
  while Spare < 40000 do
  begin
    var D := TObjectDictionary<Integer, TItem>.Create([TDictionaryOwnership.doOwnsValues]);
    for var I := 1 to COUNT do
      D.Add(I, TItem.Create);
    Destroyed := 0;
    Failed := False;
    try
      Take(Taken, 515000 - Spare);
      D.Clear;
    except
      on EOutOfMemory do
        Failed := True;
    end;
    Take(Taken, 0);
    if Destroyed <> COUNT - D.Count then
      Inc(Wrong);
    if Failed then
      if D.Count = 0 then
        Inc(Emptied)
      else
        Inc(Kept);
    D.Free;
    if Destroyed <> COUNT then
      Inc(Wrong);
    Inc(Spare, 250);
  end;
  WriteLn('owned: emptied ', Emptied > 0, ', kept ', Kept > 0, ', wrong ', Wrong);
end;

var
  Numbers: TArray<Integer>;
  Bytes: TArray<Byte>;

begin
  SetLength(Numbers, 256);
  SetLength(Bytes, 256);
  for var I := 0 to 255 do
  begin
    Numbers[I] := I;
    Bytes[I] := Byte(255 - I);
  end;
  Sweep<Integer, Integer>('Integer, Integer', Numbers, Numbers);
  Sweep<Integer, Byte>('Integer, Byte', Numbers, Bytes);
  Sweep<Byte, Integer>('Byte, Integer', Bytes, Numbers);
  Sweep<Byte, Byte>('Byte, Byte', Bytes, Bytes);
  Clearing<Integer, Integer>('Integer, Integer', Numbers, Numbers);
  Clearing<Integer, Byte>('Integer, Byte', Numbers, Bytes);
  Clearing<Byte, Integer>('Byte, Integer', Bytes, Numbers);
  Clearing<Byte, Byte>('Byte, Byte', Bytes, Bytes);
  Huge;
  ClearingOwned;
end.
