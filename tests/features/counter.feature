Feature: Counter

  Scenario: Every click counts
    Given I am on "/counter.html"
    Then the element "#display" should have the text "0"
    When I click the "+1" button
    Then the element "#display" should have the text "1"
    When I click the "+1" button
    And I click the "+1" button
    Then the element "#display" should have the text "3"
