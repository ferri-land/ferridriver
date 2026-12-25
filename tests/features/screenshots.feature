Feature: Pictures

  Scenario: Of the page
    Given I am on "/grid.html"
    Then I take a screenshot

  Scenario: Of an element
    Given I am on "/input/button.html"
    Then I take a screenshot of the "Click target" button
