program PackedWordArraysMemory;

// An element of a dynamic array takes the size of its type for `Byte`, `Integer`, `Cardinal`,
// `Single`, their distinct types and the subranges of `Integer` and `Cardinal`, and one slot of
// eight bytes for the others (types.md 9), in what the isolate is counted to use.

uses
  Puy.Runtime;

type
  TOffset = -5..100;
  TBig = 0..4000000000;
  TOctets = 0..255;
  TOctet = type Byte;
  TAddr = type Cardinal;
  TCoord = type Single;

procedure Check<T>(const Name: string);
begin
  var Before := TMemory.IsolateUsed;
  var A: TArray<T>;
  SetLength(A, 1000000);
  WriteLn(Name, ': ', (TMemory.IsolateUsed - Before) div Length(A));
end;

begin
  Check<Byte>('Byte');
  Check<Integer>('Integer');
  Check<Cardinal>('Cardinal');
  Check<Single>('Single');
  Check<TOffset>('-5..100');
  Check<TOctets>('0..255');
  Check<TBig>('0..4000000000');
  Check<TAddr>('type Cardinal');
  Check<TCoord>('type Single');
  Check<TOctet>('type Byte');
  Check<ShortInt>('ShortInt');
  Check<Word>('Word');
  Check<Char>('Char');
  Check<Boolean>('Boolean');
  Check<Int64>('Int64');
  Check<Double>('Double');
end.
