unit Puy.Net.Http.Internal;

// Shared ticket subprotocol names for WebSocket and AuthTickets.

interface

const
  // The subprotocol a client offers with a ticket, and the server chooses when it speaks none
  // of the others (docs/spec/stdlib/Puy.Net.WebSocket/README.md 2.1, 2.2); Puy.Net.AuthTickets
  // reads the ticket after the prefix.
  TicketMark = 'puy.ticket';
  TicketSubprotocolPrefix = 'puy.ticket.';

implementation

end.
