program StdlibDictionaryAppendRemove;

// Adding and removing entries of TDictionary<K, V> (collections.md 7.3, spec/bytecode.md 2.23
// HashAppend / HashRemove): an entry removed from anywhere in the chain of its bucket leaves the
// others found and in insertion order, also once the holes are squeezed out and after more
// entries are added; a removed entry lets go of its key, then of its value (each slot of a flat
// record value in order), for keys and values of every layout: one-slot values counted by their
// kind, flat records and static arrays, records too wide to be flat, keys of bytes. No leak.

uses System.SysUtils, System.Generics.Collections;

type
  TName = class(TRefObject)
  public
    Text: string;
    constructor Create(const AText: string);
    destructor Destroy; override;
  end;

  // Flat: an Integer, a string and a reference counted instance
  TFlat = record
    N: Integer;
    S: string;
    O: TName;
  end;

  // Too wide to be flat (more than 16 slots): a box
  TWide = record
    O: TName;
    Pad: array[0..19] of Integer;
  end;

  TPairOfNames = array[0..1] of TName;

constructor TName.Create(const AText: string);
begin
  inherited Create;
  Text := AText;
end;

destructor TName.Destroy;
begin
  WriteLn('  destroyed ', Text);
  inherited;
end;

function Flat(N: Integer; const Name: string): TFlat;
begin
  Result := Default(TFlat);
  Result.N := N;
  Result.S := 's' + IntToStr(N);
  Result.O := TName.Create(Name);
end;

function WideOf(const Name: string; Last: Integer): TWide;
begin
  Result := Default(TWide);
  Result.O := TName.Create(Name);
  Result.Pad[19] := Last;
end;

function NamesOf(const First, Second: string): TPairOfNames;
begin
  Result := Default(TPairOfNames);
  Result[0] := TName.Create(First);
  Result[1] := TName.Create(Second);
end;

// Removes the keys 0, 3, 6, ... then 1, 4, 7, ... of 0..Count - 1 (entries all over the chains),
// checking after each round that exactly the keys left are found, in insertion order.
procedure Chains;
var
  D: TDictionary<Integer, string>;
  I, Round, Found: Integer;
  S, Order: string;
begin
  WriteLn('chains');
  D := TDictionary<Integer, string>.Create;
  for I := 0 to 299 do
    D.Add(I, 'v' + IntToStr(I));
  for Round := 0 to 1 do
  begin
    I := Round;
    while I < 300 do
    begin
      D.Remove(I);
      Inc(I, 3);
    end;
    Found := 0;
    for I := 0 to 299 do
      if D.TryGetValue(I, S) then
      begin
        if (I mod 3 <= Round) or (S <> 'v' + IntToStr(I)) then
          WriteLn('  wrong entry ', I);
        Inc(Found);
      end
      else if I mod 3 > Round then
        WriteLn('  lost ', I);
    WriteLn('  round ', Round, ': ', Found, ' found, count ', D.Count);
  end;
  // The holes were squeezed out on the way; the order is still that of the insertion
  Order := '';
  for I in D.Keys do
    if Length(Order) < 30 then
      Order := Order + IntToStr(I) + ' ';
  WriteLn('  order: ', Order);
  D.Add(0, 'again');
  D.Add(1000, 'new');
  WriteLn('  last two: ', D.ToArray[D.Count - 2].Value, ' ', D.ToArray[D.Count - 1].Value);
  try
    D.Add(1000, 'twice');
  except
    on E: EListError do
      WriteLn('  ', E.ClassName, ': ', E.Message);
  end;
  WriteLn('  count ', D.Count);
  D.Free;
end;

// One-slot keys and values counted by their kind: reference counted instances (the key held by
// the caller's temporary goes at the end of RemoveCounted).
var
  C: TDictionary<TName, TName>;

procedure AddCounted(const Key, Value: string);
begin
  C.Add(TName.Create(Key), TName.Create(Value));
end;

procedure RemoveCounted(Index: Integer);
begin
  WriteLn('removing entry ', Index);
  C.Remove(C.Keys.ToArray[Index]);
  WriteLn('removed');
end;

procedure Counted;
begin
  WriteLn('counted');
  C := TDictionary<TName, TName>.Create;
  AddCounted('a', 'va');
  AddCounted('b', 'vb');
  AddCounted('c', 'vc');
  RemoveCounted(1);
  AddCounted('b2', 'vb2');
  RemoveCounted(0);
  WriteLn('freeing');
  C.Free;
end;

// Keys and values laid out flat (records, static arrays), records in boxes and keys of bytes,
// which HashAppend leaves to the Pascal body, are removed by HashRemove. Each step is a routine of
// its own, so that the temporaries it makes go at its end.
var
  F: TDictionary<TName, TFlat>;
  W: TDictionary<Integer, TWide>;
  A: TDictionary<Byte, TPairOfNames>;

procedure AddLayouts;
begin
  F := TDictionary<TName, TFlat>.Create;
  F.Add(TName.Create('key1'), Flat(1, 'value1'));
  F.Add(TName.Create('key2'), Flat(2, 'value2'));
  W := TDictionary<Integer, TWide>.Create;
  W.Add(1, WideOf('wide1', 1));
  W.Add(2, WideOf('wide2', 2));
  A := TDictionary<Byte, TPairOfNames>.Create;
  A.Add(7, NamesOf('first7', 'second7'));
  A.Add(8, NamesOf('first8', 'second8'));
end;

procedure RemoveFlat;
begin
  WriteLn('removing key1');
  F.Remove(F.Keys.ToArray[0]);
end;

procedure ShowLayouts;
begin
  WriteLn('  flat: count ', F.Count, ', ', F.ToArray[0].Value.S, ' ', F.ToArray[0].Value.O.Text);
  WriteLn('  wide: count ', W.Count, ', ', W[2].O.Text, ' ', W[2].Pad[19]);
  WriteLn('  bytes: count ', A.Count, ', ', A[8][1].Text);
end;

procedure Layouts;
begin
  WriteLn('layouts');
  AddLayouts;
  RemoveFlat;
  WriteLn('removing wide 1');
  W.Remove(1);
  WriteLn('removing byte 7');
  A.Remove(7);
  ShowLayouts;
  WriteLn('freeing');
  F.Free;
  W.Free;
  A.Free;
end;

begin
  Chains;
  Counted;
  Layouts;
  WriteLn('done');
end.
