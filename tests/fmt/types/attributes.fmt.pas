program Attributes;
type
  [Serializable]
  TOrder = class
  public
    [JsonName('id')]
    Id: Integer;
    [Test, Ignore]
    procedure Run;
    [Test] [Ignore]
    procedure Skip;
    [Test]
    [Category('slow')]
    procedure Slow;
    procedure Save(const [Ref] Data: TBytes);
    [
      Short('s'),
      Required,
      Help('Start in the host time zone, as in 2026-03-05T15:00 or 2026-03-05T15:00:00.')
    ]
    Start: string;
  end;
begin
end.
