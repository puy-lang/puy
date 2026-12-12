program MeetingPlanner;

// A small command line tool that plans a weekly meeting across time zones: it reads the
// meeting from the arguments, shows every attendee's local time and prints the agenda as
// Markdown and as HTML.

uses
  Puy.CommandLine,
  Puy.Markdown,
  Puy.Serialization,
  Puy.Time,
  System.DateUtils,
  System.SysUtils;

type
  [Help('Show a weekly meeting in the local time of every attendee.')]
  [Version('1.0.0')]
  TMeetingArgs = record
    [Positional, Required, Help('Title of the meeting.')]
    Title: string;
    [
      Short('s'),
      Required,
      Help('Start in the host time zone (2026-03-05T15:00).'),
      ValueName('LOCAL_TIME')
    ]
    Start: TDateTime;
    [Short('z'), Help('Time zone of the host.'), ValueName('ZONE')]
    HostZone: string;
    [Short('d'), Help('Length as an ISO 8601 duration.')]
    Duration: TTimeSpan;
    [Short('w'), Help('Number of weekly meetings to plan.')]
    Weeks: Integer;
    [Short('a'), Help('Time zone of an attendee (repeatable).'), ValueName('ZONE')]
    Attendee: TArray<string>;
  end;

  TMeeting = record
    StartAt: TInstant;
    EndAt: TInstant;
  end;

function DefaultArgs: TMeetingArgs;
begin
  Result := Default(TMeetingArgs);
  Result.HostZone := 'UTC';
  Result.Duration := TTimeSpan.FromHours(1);
  Result.Weeks := 1;
end;

// Used when the program runs without arguments (as the examples do).
function SampleArguments: TArray<string>;
begin
  Result := [
    'Release planning',
    '--start',
    '2026-03-05T15:00',
    '-z',
    'Europe/London',
    '--duration',
    'PT45M',
    '-w',
    '3',
    '-a',
    'Asia/Tokyo',
    '-a',
    'America/New_York',
    '--attendee',
    'Australia/Sydney'
  ];
end;

// The weekly meetings keep the same wall-clock time in the host zone, so the start instant
// moves when the host crosses a daylight saving change, and an attendee's local time moves
// when the attendee does.
function PlanMeetings(const Args: TMeetingArgs; const Host: TTimeZone): TArray<TMeeting>;
begin
  SetLength(Result, Args.Weeks);
  for var Week := 0 to Args.Weeks - 1 do
  begin
    Result[Week].StartAt := TInstant.FromLocal(IncDay(Args.Start, 7 * Week), Host);
    Result[Week].EndAt := Result[Week].StartAt + Args.Duration;
  end;
end;

function FormatOffset(const Offset: TTimeSpan): string;
begin
  var Minutes := Round(Offset.TotalMinutes);
  var Sign := '+';
  if Minutes < 0 then
  begin
    Sign := '-';
    Minutes := -Minutes;
  end;
  Result := Format('UTC%s%.2d:%.2d', [Sign, Minutes div 60, Minutes mod 60]);
end;

// One table cell: the local start and end, the offset and a mark for daylight saving time.
function LocalSlot(const Meeting: TMeeting; const Zone: TTimeZone): string;
begin
  var LocalStart := Meeting.StartAt.ToLocal(Zone);
  var LocalEnd := Meeting.EndAt.ToLocal(Zone);
  Result := FormatDateTime('ddd d mmm hh:nn', LocalStart) + '–' +
      FormatDateTime('hh:nn', LocalEnd);
  if DateOf(LocalEnd) <> DateOf(LocalStart) then
    Result := Result + ' (+1 day)';
  Result := Result + ' ' + FormatOffset(Meeting.StartAt.UtcOffset(Zone));
  if Meeting.StartAt.IsDaylightTime(Zone) then
    Result := Result + ' *DST*';
end;

function DescribeWait(const Meeting: TMeeting; const Now: TInstant): string;
begin
  if Meeting.StartAt <= Now then
    Exit('The first meeting has already started.');
  var Wait := Meeting.StartAt - Now;
  Result := Format(
    'The first meeting starts in %d days and %d hours.',
    [Trunc(Wait.TotalDays), Wait.Hours]
  );
end;

function BuildAgenda(
  const Args: TMeetingArgs;
  const Meetings: TArray<TMeeting>;
  const Zones: TArray<TTimeZone>
): string;
begin
  Result := '# ' + Args.Title + #10#10 +
      'Every week at **' + FormatDateTime('hh:nn', Args.Start) + '** in `' + Args.HostZone +
      '`, for ' + IntToStr(Round(Args.Duration.TotalMinutes)) + ' minutes.' + #10#10;

  // A GFM table: one row per zone, one column per week.
  var Header := '| Zone |';
  var Rule := '|:---|';
  for var Week := 1 to Length(Meetings) do
  begin
    Header := Header + ' Week ' + IntToStr(Week) + ' |';
    Rule := Rule + '---:|';
  end;
  Result := Result + Header + #10 + Rule + #10;
  for var Zone in Zones do
  begin
    var Row := '| ' + Zone.Name + ' |';
    for var Meeting in Meetings do
      Row := Row + ' ' + LocalSlot(Meeting, Zone) + ' |';
    Result := Result + Row + #10;
  end;

  Result := Result + #10 + 'Times marked *DST* are daylight saving time.' + #10#10 +
      '- [x] Pick a time that works in every zone' + #10 +
      '- [ ] Send the invitation (UTC start: ' + Meetings[0].StartAt.ToString + ')' + #10;
end;

var
  Args: TMeetingArgs;
  Res: TCommandLineResult;
  Raw: TArray<string>;
  Zones: TArray<TTimeZone>;

begin
  // A mistyped option is reported with a suggestion and the usage line.
  if not TCommandLine.TryParse<TMeetingArgs>(
    [
      'Standup',
      '--start',
      '2026-03-05T09:00',
      '--atendee',
      'Asia/Tokyo'
    ],
    DefaultArgs,
    Args,
    Res
  ) then
  begin
    WriteLn('Rejected arguments (exit code ', Res.ExitCode, '):');
    Write(Res.Text);
    WriteLn;
  end;

  Raw := TCommandLine.Arguments;
  if Length(Raw) = 0 then
    Raw := SampleArguments;
  Args := TCommandLine.Parse<TMeetingArgs>(Raw, DefaultArgs);
  // At least one meeting is needed to build the table and the wait message.
  if Args.Weeks < 1 then
  begin
    WriteLn(ErrOutput, 'error: --weeks must be at least 1');
    Halt(2);
  end;

  var Host := TTimeZone.FromName(Args.HostZone);
  Zones := [Host];
  for var Name in Args.Attendee do
  begin
    var Zone: TTimeZone;
    if TTimeZone.TryFromName(Name, Zone) then
      Zones := Zones + [Zone]
    else
      WriteLn('Skipping unknown time zone ', Name);
  end;

  var Meetings := PlanMeetings(Args, Host);
  WriteLn(DescribeWait(Meetings[0], TInstant.Now));
  WriteLn;

  var Agenda := BuildAgenda(Args, Meetings, Zones);
  WriteLn('--- Markdown ---');
  Write(Agenda);
  WriteLn('--- HTML ---');
  Write(TMarkdown.ToHtml(Agenda));
end.
