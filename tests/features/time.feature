Feature: Time

  Scenario: Time passes when a step says so
    Given the time is "2030-01-02T10:00:00Z"
    And I am on "/waiting.html"
    When I click the "Add hidden element" button
    Then I should not see "Hidden for now"
    When 2 seconds pass
    Then I should see "Hidden for now"
