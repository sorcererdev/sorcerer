# frozen_string_literal: true

module Booking
  # A table held for the night.
  class Reservation
    attr_reader :table

    def initialize(table)
      @table = table
    end

    def for?(other)
      table == other
    end
  end
end
