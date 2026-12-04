# frozen_string_literal: true

require_relative "models"

module Booking
  # Closes a table.
  class CloseTable
    def close_table(bookings, table)
      raise NotImplementedError, "not implemented"
    end

    def self.open?(booking)
      !booking.nil?
    end
  end
end
