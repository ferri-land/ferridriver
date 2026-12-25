Feature: Clicks

  Scenario: Click a button
    Given I am on "/counter.html"
    When I click the "+1" button
    Then the element "#display" should have the text "1"

  Scenario: Double-click a label
    Given I am on "/todomvc.html"
    When I type "Buy milk" into the "What needs to be done?" field
    And I press "Enter"
    And I double-click the text "Buy milk"
    Then the element ".edit" should have the value "Buy milk"

  Scenario: Click what is far down the page
    Given I am on "/input/scrollable.html"
    When I click the "50: not clicked" button
    And I click the last button
    Then I should see 2 "clicked" buttons

  Scenario: Right-click a button
    Given I am on "/input/scrollable.html"
    When I right-click the "7: not clicked" button
    Then I should see the "context menu" button
