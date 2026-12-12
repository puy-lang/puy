// Time zones (docs/spec/stdlib/System.DateUtils/README.md 7). A TTimeZone answers, for a local
// time, the offset of standard time, what daylight saving time adds and the kind of the time
// (DoGetOffsetsAndType); the other members are worked out from that. A program can derive its own
// zones. FromName gives the zones of the bundled time zone data, Local the current time zone.

type
  // The kind of a local time: standard time, daylight saving time, a time that happens twice
  // (the clocks went back) and a time that does not happen (the clocks went forward)
  TLocalTimeType = (lttStandard, lttDaylight, lttAmbiguous, lttInvalid);

  // A local time that does not happen in the zone (lttInvalid)
  ELocalTimeInvalid = class(Exception);
  // FromName of a name the bundled data does not have (Puy's own)
  ETimeZoneNotFound = class(Exception);

  TTimeZone = class abstract
  private
    type
      // What DoGetOffsetsAndType gives
      TQuery = record
        Offset, DstSave: Int64;
        Kind: TLocalTimeType;
      end;
    var
      FIsDefault: Boolean;
    function GetID: string;
    function GetDisplayNameNow: string;
    function GetAbbreviationNow: string;
    function GetUtcOffsetNow: TTimeSpan;
    class function GetLocal: TTimeZone; static;
    // The offsets and the kind of ADateTime; ELocalTimeInvalid for lttInvalid when NoInvalid.
    function Query(const ADateTime: TDateTime; NoInvalid: Boolean): TQuery;
    // The offset in seconds (ELocalTimeInvalid for an invalid time)
    function OffsetSeconds(const ADateTime: TDateTime; const ForceDaylight: Boolean): Int64;
    // The offset in seconds at the UTC time ADateTime, for a zone that knows it exactly
    // (the zones of the data and of the host): ToLocalTime uses it instead of Delphi's rule.
    // False when the zone does not (a program's own zones).
    function UtcOffsetAt(const ADateTime: TDateTime; out Offset: Int64): Boolean; virtual;
  protected
    // For the local time ADateTime: the offset of standard time from UTC (AOffset, seconds east)
    // and what daylight saving time adds to it (ADstSave, seconds), and its kind
    procedure DoGetOffsetsAndType(
      const ADateTime: TDateTime;
      out AOffset, ADstSave: Int64;
      out AType: TLocalTimeType
    ); virtual; abstract;
    function DoGetDisplayName(const ADateTime: TDateTime; const ForceDaylight: Boolean): string;
        virtual; abstract;
    function DoGetID: string; virtual; abstract;
  public
    // The offset from UTC at the local time ADateTime: standard time, or with daylight saving
    // time for lttDaylight (and lttAmbiguous when ForceDaylight). ELocalTimeInvalid for
    // lttInvalid, as all the members that take a ForceDaylight but the Is…Time ones.
    function GetUtcOffset(
      const ADateTime: TDateTime;
      const ForceDaylight: Boolean = False
    ): TTimeSpan;
    function ToUniversalTime(
      const ADateTime: TDateTime;
      const ForceDaylight: Boolean = False
    ): TDateTime;
    // The local time of the UTC time ADateTime
    function ToLocalTime(const ADateTime: TDateTime): TDateTime;
    function GetDisplayName(
      const ADateTime: TDateTime;
      const ForceDaylight: Boolean = False
    ): string;
    // GMT, GMT+09, GMT-03:30 from the offset
    function GetAbbreviation(
      const ADateTime: TDateTime;
      const ForceDaylight: Boolean = False
    ): string;
    function GetLocalTimeType(const ADateTime: TDateTime): TLocalTimeType;
    function IsStandardTime(
      const ADateTime: TDateTime;
      const ForceDaylight: Boolean = False
    ): Boolean;
    function IsInvalidTime(const ADateTime: TDateTime): Boolean;
    function IsAmbiguousTime(const ADateTime: TDateTime): Boolean;
    function IsDaylightTime(
      const ADateTime: TDateTime;
      const ForceDaylight: Boolean = False
    ): Boolean;

    property ID: string read GetID;
    // Of the local time now
    property DisplayName: string read GetDisplayNameNow;
    property Abbreviation: string read GetAbbreviationNow;
    property UtcOffset: TTimeSpan read GetUtcOffsetNow;
    // The current time zone (owned by the runtime; do not free it)
    class property Local: TTimeZone read GetLocal;

    // Puy's own members.
    // The zone of the bundled data named Name (an IANA name or link, case-sensitive), owned by
    // the runtime; ETimeZoneNotFound when the data has no such zone.
    class function FromName(const Name: string): TTimeZone; static;
    class function TryFromName(const Name: string; out Zone: TTimeZone): Boolean; static;
    // UTC (the zone UTC of the bundled data)
    class function Utc: TTimeZone; static;
    // The names of the bundled data, sorted
    class function Names: TArray<string>; static;
    // The version of the bundled data (2026e)
    class function DataVersion: string; static;
    // The IANA name, the TZ rule of a POSIX TZ, or empty for the OS's offsets (as ID)
    property Name: string read GetID;
    // Whether this is the UTC that Local falls back to when the host gives no time zone
    property IsDefault: Boolean read FIsDefault;
  end;

// ADateTime in the current time zone to UTC (TTimeZone.Local.ToUniversalTime), or the local time
// ADateTime of the offset AOffset (local = UTC + AOffset) to UTC. Puy's own: Delphi XE4 does
// not have them.
function LocalTimeToUniversal(const ADateTime: TDateTime): TDateTime; overload;
function LocalTimeToUniversal(
  const ADateTime: TDateTime;
  const AOffset: TTimeSpan
): TDateTime; overload;
// UTC to the current time zone (TTimeZone.Local.ToLocalTime), or to the local time of AOffset.
function UniversalTimeToLocal(const ADateTime: TDateTime): TDateTime; overload;
function UniversalTimeToLocal(
  const ADateTime: TDateTime;
  const AOffset: TTimeSpan
): TDateTime; overload;
